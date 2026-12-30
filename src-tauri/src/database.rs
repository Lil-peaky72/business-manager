//! Adapter from the startup port to `business_manager_db::Database`.
//! All persistence behaviour lives in that crate.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use bm_core::database::{
    DatabaseContext, DatabaseError, DatabaseErrorCode, DatabaseInfo, LocalDatabase,
};
use business_manager_db::{Database, DatabaseError as EngineError};
use business_manager_identity::{IdentityError, Store};
use business_manager_licensing::installed::{self, Memory};
use business_manager_licensing::TrustedKeys;
use business_manager_operations::insight::{self, Health};
use business_manager_operations::OpsError;
use business_manager_recovery::{finish_pending, remove_leftovers, Prepared};
use rusqlite::ErrorCode;

use crate::key::{self, KeyProtector};

pub use business_manager_recovery::{DATABASE_FILE, KEY_FILE};
pub const DEVICE_KEY_FILE: &str = "device.key";
/// What this computer remembers about the licence, outside the records.
pub const LICENCE_MEMORY_FILE: &str = "licence.memory";
/// Copies made before this version changed the structure of the records.
const UPGRADE_COPIES: &str = "before-upgrade";
/// Copies made before a new version of the program was installed.
const UPDATE_COPIES: &str = "before-update";
const UPDATE_COPIES_KEPT: usize = 2;
/// Public keys whose licences this build accepts. Empty until the vendor has
/// made a signing key; nothing depends on a licence meanwhile.
const LICENCE_KEYS: &str = include_str!("../resources/trust/licence-keys.json");

/// The mutex-guarded handle required by DATABASE_INTERFACE.md.
pub struct EncryptedDatabase {
    protector: Box<dyn KeyProtector>,
    database: Mutex<Option<Database>>,
    data_dir: OnceLock<PathBuf>,
    /// The file was checked while opening, so the start need not do it twice.
    just_checked: AtomicBool,
    /// Held while a second connection reads, so the files are not swapped then.
    beside: Mutex<()>,
    /// Public keys whose licences count.
    trusted: TrustedKeys,
}

impl EncryptedDatabase {
    pub fn new(protector: Box<dyn KeyProtector>) -> Self {
        Self {
            protector,
            database: Mutex::new(None),
            data_dir: OnceLock::new(),
            just_checked: AtomicBool::new(false),
            beside: Mutex::new(()),
            trusted: TrustedKeys::from_json(LICENCE_KEYS).unwrap_or_default(),
        }
    }

    /// For tests: accept licences signed by other keys than the built-in ones.
    pub fn with_licence_keys(mut self, trusted: TrustedKeys) -> Self {
        self.trusted = trusted;
        self
    }

    pub fn licence_keys(&self) -> &TrustedKeys {
        &self.trusted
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
        self.require_open_licence(database)
            .map_err(|_| crate::access_control::AccessError::LicenceEnded)?;
        operation(database)
    }

    /// Runs long reading on a second connection, so selling goes on meanwhile.
    /// One at a time. The work may use this database as well, but not swap it.
    pub fn beside<T>(
        &self,
        work: impl FnOnce(&Database) -> Result<T, OpsError>,
    ) -> Result<T, OpsError> {
        let _beside = self.beside.lock().unwrap_or_else(PoisonError::into_inner);
        let database = {
            // Only while the first connection is open are the files in place.
            let slot = self.lock();
            if slot.is_none() {
                return Err(OpsError::Unavailable);
            }
            let data_dir = self.data_dir()?;
            let path = data_dir.join(DATABASE_FILE);
            let key = key::load_or_create(&data_dir.join(KEY_FILE), &path, self.protector.as_ref())
                .map_err(OpsError::Storage)?;
            Database::open_beside(&path, &key)?
        };
        database.steady(|database| work(database))?
    }

    /// Checks all records now and keeps the outcome for the dashboard.
    pub fn check_health(&self) -> Result<Health, OpsError> {
        let health = self.beside(insight::check_health)?;
        self.with_operations(|db| insight::save_health(db, &health))?;
        Ok(health)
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

    /// Keeps a checked copy of the records, under the same key, before a new
    /// version of the program is installed. Without open records there is
    /// nothing to copy, and the installer does not touch the files.
    pub fn copy_before_update(&self) -> Result<(), OpsError> {
        if !self.is_open() {
            return Ok(());
        }
        let data_dir = self.data_dir()?;
        let folder = data_dir.join(UPDATE_COPIES);
        let storage = |error: std::io::Error| OpsError::Storage(error.to_string());
        std::fs::create_dir_all(&folder).map_err(storage)?;
        let key = key::load_or_create(
            &data_dir.join(KEY_FILE),
            &data_dir.join(DATABASE_FILE),
            self.protector.as_ref(),
        )
        .map_err(OpsError::Storage)?;
        self.beside(|db| {
            let now: String = db.read(|c| {
                c.query_row("SELECT strftime('%Y%m%d-%H%M%f','now')", [], |row| {
                    row.get(0)
                })
            })?;
            let name = format!("{now} before leaving {}.db", env!("CARGO_PKG_VERSION"));
            Ok(db.backup_to(folder.join(name), &key)?)
        })?;
        // Their names begin with the moment, so the newest come last.
        let mut copies: Vec<PathBuf> = std::fs::read_dir(&folder)
            .map_err(storage)?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        copies.sort();
        let (unfinished, mut whole): (Vec<_>, Vec<_>) = copies
            .into_iter()
            .partition(|path| path.extension().is_none_or(|kind| kind != "db"));
        whole.truncate(whole.len().saturating_sub(UPDATE_COPIES_KEPT));
        for old in unfinished.into_iter().chain(whole) {
            if let Err(error) = std::fs::remove_file(&old) {
                log::warn!("an old copy stays: {error}");
            }
        }
        Ok(())
    }

    /// Waits for work in progress and closes the file, before the program ends.
    pub fn close(&self) {
        let _beside = self.beside.lock().unwrap_or_else(PoisonError::into_inner);
        *self.lock() = None;
    }

    /// After [`Self::close`], if the program goes on after all.
    pub fn reopen(&self) -> Result<(), DatabaseError> {
        let mut slot = self.lock();
        if slot.is_none() {
            if let Some(data_dir) = self.data_dir.get() {
                *slot = Some(self.open(data_dir)?);
            }
        }
        Ok(())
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
        let _beside = self.beside.lock().unwrap_or_else(PoisonError::into_inner);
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
        let internal = |e: OpsError| DatabaseError {
            code: DatabaseErrorCode::Internal,
            detail: e.to_string(),
        };
        let known = self.licence_memory(data_dir);
        installed::recall(&mut database, &self.trusted, &known).map_err(internal)?;
        installed::note_today(&mut database, &self.trusted).map_err(internal)?;
        self.remember_licence(&database, data_dir);
        Ok(database)
    }

    fn licence_memory(&self, data_dir: &Path) -> Vec<Memory> {
        std::fs::read(data_dir.join(LICENCE_MEMORY_FILE))
            .ok()
            .and_then(|protected| self.protector.unprotect(&protected).ok())
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .unwrap_or_default()
    }

    /// Never a reason to stop work: the records hold the licence as well.
    fn remember_licence(&self, database: &Database, data_dir: &Path) {
        let result = (|| -> Result<(), String> {
            let Some(now) =
                installed::memory(database, &self.trusted).map_err(|e| e.to_string())?
            else {
                return Ok(());
            };
            let mut all = self.licence_memory(data_dir);
            if all.contains(&now) {
                return Ok(());
            }
            all.retain(|m| m.business_id != now.business_id);
            all.push(now);
            let plain = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
            let protected = self.protector.protect(&plain)?;
            key::write_durably(&data_dir.join(LICENCE_MEMORY_FILE), &protected)
                .map_err(|e| e.to_string())
        })();
        if let Err(detail) = result {
            log::warn!("the licence was not remembered: {detail}");
        }
    }

    /// Runs work that may change the licence, or notes the day, and remembers
    /// the outcome outside the records.
    pub fn with_licence<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, OpsError>,
    ) -> Result<T, OpsError> {
        let mut slot = self.lock();
        let database = slot.as_mut().ok_or(OpsError::Unavailable)?;
        let result = operation(database)?;
        self.remember_licence(database, self.data_dir()?);
        Ok(result)
    }

    fn require_open_licence(&self, database: &Database) -> Result<(), OpsError> {
        installed::closed_by(database, &self.trusted)?.map_or(Ok(()), Err)
    }

    /// Runs everyday work: everything a business records and looks at. Closed
    /// once the licence has ended.
    pub fn with_business<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, OpsError>,
    ) -> Result<T, OpsError> {
        let mut slot = self.lock();
        let database = slot.as_mut().ok_or(OpsError::Unavailable)?;
        self.require_open_licence(database)?;
        operation(database)
    }

    /// Runs what must always work: licence, backup, restore, full download and
    /// sending recorded work. The services check the actor again inside their
    /// own transaction.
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
        self.just_checked.store(true, Ordering::Relaxed);
        remove_leftovers(&context.data_dir);
        Ok(())
    }

    fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
        let mut slot = self.lock();
        if self.just_checked.swap(false, Ordering::Relaxed) {
            if let Some(database) = slot.as_ref() {
                let version = database.schema_version().map_err(translate)?;
                return Ok(DatabaseInfo {
                    schema_version: u32::try_from(version).unwrap_or(u32::MAX),
                });
            }
        }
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
