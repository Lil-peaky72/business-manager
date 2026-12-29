//! Adapter from the startup port to `business_manager_db::Database`.
//! All persistence behaviour lives in that crate.

use std::sync::{Mutex, MutexGuard, PoisonError};

use bm_core::database::{
    DatabaseContext, DatabaseError, DatabaseErrorCode, DatabaseInfo, LocalDatabase,
};
use business_manager_db::{Database, DatabaseError as EngineError};
use business_manager_identity::{IdentityError, Store};
use business_manager_operations::OpsError;
use rusqlite::ErrorCode;

use crate::key::{self, KeyProtector};

pub const DATABASE_FILE: &str = "business.db";
pub const KEY_FILE: &str = "database.key";

/// The mutex-guarded handle required by DATABASE_INTERFACE.md.
pub struct EncryptedDatabase {
    protector: Box<dyn KeyProtector>,
    database: Mutex<Option<Database>>,
}

impl EncryptedDatabase {
    pub fn new(protector: Box<dyn KeyProtector>) -> Self {
        Self {
            protector,
            database: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Database>> {
        self.database.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run an access-control operation against the open encrypted database.
    /// The caller must supply an actor obtained from the authenticated identity service.
    pub fn with_access<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, crate::access_control::AccessError>,
    ) -> Result<T, crate::access_control::AccessError> {
        let mut slot = self.lock();
        let database = slot.as_mut().ok_or_else(|| {
            crate::access_control::AccessError::Storage("database is not initialized".to_owned())
        })?;
        operation(database)
    }

    /// Runs a catalogue, pricing, location or stock operation. The services
    /// check the actor again inside their own transaction.
    pub fn with_operations<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, OpsError>,
    ) -> Result<T, OpsError> {
        operation(self.lock().as_mut().ok_or(OpsError::Unavailable)?)
    }
}

impl Store for EncryptedDatabase {
    fn with_database<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, IdentityError>,
    ) -> Result<T, IdentityError> {
        operation(self.lock().as_mut().ok_or(IdentityError::Unavailable)?)
    }
}

impl LocalDatabase for EncryptedDatabase {
    fn initialize(&self, context: &DatabaseContext) -> Result<(), DatabaseError> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Ok(());
        }
        let path = context.data_dir.join(DATABASE_FILE);
        let key = key::load_or_create(
            &context.data_dir.join(KEY_FILE),
            &path,
            self.protector.as_ref(),
        )
        .map_err(|detail| DatabaseError {
            code: DatabaseErrorCode::KeyUnavailable,
            detail,
        })?;
        *slot = Some(Database::open(&path, &key).map_err(translate)?);
        Ok(())
    }

    fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
        let mut slot = self.lock();
        let result = check(slot.as_ref());
        if result.is_err() {
            // A retry must reopen the file rather than reuse a suspect handle.
            *slot = None;
        }
        result
    }
}

fn check(database: Option<&Database>) -> Result<DatabaseInfo, DatabaseError> {
    let internal = |detail: &str| DatabaseError {
        code: DatabaseErrorCode::Internal,
        detail: detail.to_owned(),
    };
    let database = database.ok_or_else(|| internal("verify called before initialize"))?;
    let report = database.integrity_check().map_err(translate)?;
    if !report.is_clean() {
        return Err(DatabaseError {
            code: DatabaseErrorCode::IntegrityFailed,
            detail: format!(
                "{} integrity messages, {} foreign key violations",
                report.integrity_messages.len(),
                report.foreign_key_violations
            ),
        });
    }
    Ok(DatabaseInfo {
        schema_version: u32::try_from(report.schema_version)
            .map_err(|_| internal("schema version out of range"))?,
    })
}

fn translate(error: EngineError) -> DatabaseError {
    let code = match &error {
        EngineError::MigrationChecksumMismatch { .. } => DatabaseErrorCode::MigrationFailed,
        EngineError::NewerSchemaVersion { .. } => DatabaseErrorCode::UnsupportedSchema,
        EngineError::IntegrityCheckFailed { .. } => DatabaseErrorCode::IntegrityFailed,
        EngineError::CheckpointBusy => DatabaseErrorCode::Locked,
        EngineError::Sqlite(e) => code_for_sqlite(e),
        EngineError::Io(_) => DatabaseErrorCode::Internal,
        EngineError::InvalidKeyLength
        | EngineError::SqlCipherUnavailable
        | EngineError::SqliteVersionTooOld { .. } => DatabaseErrorCode::Internal,
    };
    DatabaseError {
        code,
        detail: error.to_string(),
    }
}

fn code_for_sqlite(error: &rusqlite::Error) -> DatabaseErrorCode {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => DatabaseErrorCode::Locked,
        // Includes a wrong key, which SQLite cannot tell apart from a damaged file.
        _ => DatabaseErrorCode::OpenFailed,
    }
}
