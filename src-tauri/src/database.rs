//! Adapter from the startup port to `business_manager_db::Database`.
//! All persistence behaviour lives in that crate.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use bm_core::database::{
    DatabaseContext, DatabaseError, DatabaseErrorCode, DatabaseInfo, LocalDatabase,
};
use business_manager_db::{Database, DatabaseError as EngineError};
use business_manager_identity::{IdentityError, Store};
use business_manager_operations::OpsError;
use business_manager_recovery::{finish_pending, remove_leftovers, Prepared};
use rusqlite::ErrorCode;

use crate::key::{self, KeyProtector};

pub use business_manager_recovery::{DATABASE_FILE, KEY_FILE};
pub const DEVICE_KEY_FILE: &str = "device.key";
/// Copies made before this version changed the structure of the records.
const UPGRADE_COPIES: &str = "before-upgrade";

/// The mutex-guarded handle required by DATABASE_INTERFACE.md.
pub struct EncryptedDatabase {
    protector: Box<dyn KeyProtector>,
    database: Mutex<Option<Database>>,
    data_dir: OnceLock<PathBuf>,
}

impl EncryptedDatabase {
    pub fn new(protector: Box<dyn KeyProtector>) -> Self {
        Self {
            protector,
            database: Mutex::new(None),
            data_dir: OnceLock::new(),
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

    pub fn data_dir(&self) -> Result<&Path, OpsError> {
        self.data_dir
            .get()
            .map(PathBuf::as_path)
            .ok_or(OpsError::Unavailable)
    }

    pub fn protector(&self) -> &dyn KeyProtector {
        self.protector.as_ref()
    }

    pub fn device_key(&self) -> Result<[u8; 32], OpsError> {
        key::device_key(&self.data_dir()?.join(DEVICE_KEY_FILE), self.protector())
            .map_err(OpsError::Storage)
    }

    /// Whether the encrypted database is open.
    pub fn is_open(&self) -> bool {
        self.lock().is_some()
    }

    /// Closes the database, puts the prepared files in place and opens them.
    /// If anything stops this, the next start completes it.
    pub fn replace_with(&self, prepared: Prepared) -> Result<(), DatabaseError> {
        let internal = |detail: String| DatabaseError {
            code: DatabaseErrorCode::Internal,
            detail,
        };
        let data_dir = self
            .data_dir
            .get()
            .ok_or_else(|| internal("the data folder is not known".to_owned()))?;
        let mut slot = self.lock();
        *slot = None;
        prepared.commit().map_err(|e| internal(e.to_string()))?;
        *slot = Some(self.open(data_dir)?);
        Ok(())
    }

    fn open(&self, data_dir: &Path) -> Result<Database, DatabaseError> {
        finish_pending(data_dir).map_err(|e| DatabaseError {
            code: DatabaseErrorCode::Internal,
            detail: e.to_string(),
        })?;
        let path = data_dir.join(DATABASE_FILE);
        let key = key::load_or_create(&data_dir.join(KEY_FILE), &path, self.protector.as_ref())
            .map_err(|detail| DatabaseError {
                code: DatabaseErrorCode::KeyUnavailable,
                detail,
            })?;
        let mut database = Database::open_keeping_copy(&path, &key, data_dir.join(UPGRADE_COPIES))
            .map_err(translate)?;
        business_manager_licensing::installed::note_today(&mut database).map_err(|e| {
            DatabaseError {
                code: DatabaseErrorCode::Internal,
                detail: e.to_string(),
            }
        })?;
        Ok(database)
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

impl business_manager_sync::Store for EncryptedDatabase {
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Database) -> Result<T, business_manager_sync::SyncError>,
    ) -> Result<T, business_manager_sync::SyncError> {
        work(self.lock().as_mut().ok_or(OpsError::Unavailable)?)
    }
}

impl LocalDatabase for EncryptedDatabase {
    fn initialize(&self, context: &DatabaseContext) -> Result<(), DatabaseError> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Ok(());
        }
        // Known even if opening fails, so a backup can still be restored.
        let _ = self.data_dir.set(context.data_dir.clone());
        *slot = Some(self.open(&context.data_dir)?);
        remove_leftovers(&context.data_dir);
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
