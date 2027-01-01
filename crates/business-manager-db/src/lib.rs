//! Encrypted SQLite persistence boundary for Business Manager.
//!
//! The host is responsible for obtaining the key from the Windows-protected key
//! provider. This crate never persists or logs the plaintext database key.

pub mod outbox;

use outbox::Change;
use rusqlite::backup::Backup;
use rusqlite::config::DbConfig;
use rusqlite::hooks::Action;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use sha2::{Digest, Sha256};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::Duration;
use thiserror::Error;
use zeroize::Zeroizing;

/// Forward-only history, oldest first. Append; never edit a shipped entry.
const MIGRATIONS: &[(i64, &str, &str)] = &[
    (
        1,
        "foundation",
        include_str!("../migrations/0001_foundation.sql"),
    ),
    (
        2,
        "identity",
        include_str!("../migrations/0002_identity.sql"),
    ),
    (
        3,
        "milestone_4_access_control",
        include_str!("../migrations/0003_access_control.sql"),
    ),
    (
        4,
        "milestone_5_inventory",
        include_str!("../migrations/0004_inventory.sql"),
    ),
    (
        5,
        "milestone_6_sales",
        include_str!("../migrations/0005_sales.sql"),
    ),
    (
        6,
        "business_details",
        include_str!("../migrations/0006_business_details.sql"),
    ),
    (
        7,
        "milestone_7_purchasing",
        include_str!("../migrations/0007_purchasing.sql"),
    ),
    (
        8,
        "milestone_8_money",
        include_str!("../migrations/0008_money.sql"),
    ),
    (
        9,
        "milestone_10_sync",
        include_str!("../migrations/0009_sync.sql"),
    ),
    (
        10,
        "milestone_11_licensing",
        include_str!("../migrations/0010_licensing.sql"),
    ),
    (
        11,
        "milestone_12_recovery",
        include_str!("../migrations/0011_recovery.sql"),
    ),
    (
        12,
        "staff_sign_in_and_costing",
        include_str!("../migrations/0012_staff_costing.sql"),
    ),
    (
        13,
        "speed_openings_barcodes",
        include_str!("../migrations/0013_speed_openings_barcodes.sql"),
    ),
    (
        14,
        "branches_and_staff",
        include_str!("../migrations/0014_branches_and_staff.sql"),
    ),
    (
        15,
        "notice_board",
        include_str!("../migrations/0015_notice_board.sql"),
    ),
];
const LATEST_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;
/// Local note of when a complete check last found the file sound.
pub const FOUND_SOUND: &str = "database.found_sound";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const JOURNAL_SIZE_LIMIT_BYTES: i64 = 64 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("database encryption key must contain exactly 32 bytes")]
    InvalidKeyLength,
    #[error("SQLCipher is not available in this build")]
    SqlCipherUnavailable,
    #[error("SQLite {actual} is older than the required 3.51.3 WAL-safe baseline")]
    SqliteVersionTooOld { actual: String },
    #[error("migration {version} checksum differs from the recorded checksum")]
    MigrationChecksumMismatch { version: i64 },
    #[error("database was created by a newer unsupported schema version {version}")]
    NewerSchemaVersion { version: i64 },
    #[error("database integrity check failed: {details}")]
    IntegrityCheckFailed { details: String },
    #[error("WAL checkpoint is busy; active readers still hold the log")]
    CheckpointBusy,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityReport {
    pub sqlite_version: String,
    pub cipher_version: String,
    pub schema_version: i64,
    pub integrity_messages: Vec<String>,
    pub foreign_key_violations: usize,
}

impl IntegrityReport {
    pub fn is_clean(&self) -> bool {
        self.integrity_messages.len() == 1
            && self.integrity_messages[0].eq_ignore_ascii_case("ok")
            && self.foreign_key_violations == 0
    }
}

/// Owns one local business database connection.
///
/// Store this inside a Mutex in Tauri managed state. Do not expose the
/// connection or arbitrary SQL execution to the React webview.
pub struct Database {
    connection: Connection,
    /// Rows touched by the transaction in progress.
    changes: Arc<Mutex<Vec<Change>>>,
}

impl Database {
    /// Opens (or creates) an encrypted database at path.
    ///
    /// key must be a random 32-byte key unwrapped by the host's OS key
    /// provider. Do not derive it from a password in this crate.
    pub fn open(path: impl AsRef<Path>, key: &[u8]) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        let path = path.as_ref();
        match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_file() && metadata.len() == 0 => {
                return Err(DatabaseError::IntegrityCheckFailed {
                    details: "database file exists but is empty (0 bytes); refusing to initialize over it".to_owned(),
                });
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => {}
        }
        start_sqlcipher();
        let connection = Connection::open(path)?;
        Self::initialize(connection, key, true, LATEST_VERSION)
    }

    /// Like [`Self::open`], but if this version must change the schema of an
    /// existing database, first writes a verified copy of it, unchanged and
    /// under the same key, into `copies`. Without that copy nothing is changed.
    pub fn open_keeping_copy(
        path: impl AsRef<Path>,
        key: &[u8],
        copies: impl AsRef<Path>,
    ) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        let path = path.as_ref();
        if std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            start_sqlcipher();
            // Target 0 opens the database as it is.
            let current = Self::initialize_unchecked(Connection::open(path)?, key, true, 0)?;
            let version = current.schema_version()?;
            if version != LATEST_VERSION || !current.checked_lately()? {
                current.require_sound()?;
            }
            if version > 0 && version < LATEST_VERSION {
                std::fs::create_dir_all(&copies)?;
                let stamp: String = current.connection.query_row(
                    "SELECT strftime('%Y%m%d-%H%M%S','now')",
                    [],
                    |row| row.get(0),
                )?;
                let name = format!("before-upgrade-v{version}-{stamp}.db");
                current.backup_to(copies.as_ref().join(name), key)?;
            } else if version == LATEST_VERSION {
                return Ok(current);
            }
        }
        Self::open(path, key)
    }

    /// Opens an encrypted in-memory database for tests and isolated operations.
    pub fn open_in_memory(key: &[u8]) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        start_sqlcipher();
        let connection = Connection::open_in_memory()?;
        Self::initialize(connection, key, false, LATEST_VERSION)
    }

    /// Opens a second, read-only connection to a file that this program already
    /// holds open, for long reads such as a backup. Work goes on beside it, and
    /// what it reads inside one [`Self::steady`] stays as it was at the start.
    pub fn open_beside(path: impl AsRef<Path>, key: &[u8]) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        start_sqlcipher();
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        harden(&connection, key)?;
        connection.execute_batch("PRAGMA query_only = ON;")?;
        Ok(Self {
            connection,
            changes: Arc::default(),
        })
    }

    /// Everything read inside sees the records as of one moment, whatever other
    /// connections write meanwhile. Only for [`Self::open_beside`].
    pub fn steady<T>(&self, work: impl FnOnce(&Self) -> T) -> Result<T, DatabaseError> {
        self.connection.execute_batch("BEGIN")?;
        // Taking the first look fixes the moment.
        let begun = self.schema_version();
        let result = begun.map(|_| work(self));
        // Nothing was written, so ending it cannot lose anything.
        let _ = self.connection.execute_batch("ROLLBACK");
        result
    }

    fn initialize(
        connection: Connection,
        key: &[u8],
        use_wal: bool,
        target: i64,
    ) -> Result<Self, DatabaseError> {
        let database = Self::initialize_unchecked(connection, key, use_wal, target)?;
        database.require_sound()?;
        Ok(database)
    }

    /// Whether a complete check, which the host makes every day beside the work,
    /// found this file sound in the last two days. With years of records the
    /// check takes many seconds, and every page is authenticated again whenever
    /// it is read.
    fn checked_lately(&self) -> Result<bool, DatabaseError> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM app_meta WHERE key = ?1
               AND value BETWEEN strftime('%Y-%m-%dT%H:%M:%fZ','now','-2 days') AND strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            [FOUND_SOUND],
            |row| row.get(0),
        )?)
    }

    fn require_sound(&self) -> Result<(), DatabaseError> {
        let report = self.integrity_check()?;
        if !report.is_clean() {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: format!(
                    "integrity={:?}; foreign_key_violations={}",
                    report.integrity_messages, report.foreign_key_violations
                ),
            });
        }
        Ok(())
    }

    fn initialize_unchecked(
        mut connection: Connection,
        key: &[u8],
        use_wal: bool,
        target: i64,
    ) -> Result<Self, DatabaseError> {
        harden(&connection, key)?;

        // Check schema compatibility before changing journal_mode on disk so a
        // newer or unmanaged database is never mutated before rejection.
        ensure_supported_schema(&connection)?;

        if use_wal {
            let mode: String =
                connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
            if !mode.eq_ignore_ascii_case("wal") {
                return Err(DatabaseError::IntegrityCheckFailed {
                    details: format!("WAL mode could not be enabled (reported {mode})"),
                });
            }
        }

        let changes: Arc<Mutex<Vec<Change>>> = Arc::default();
        let log = changes.clone();
        connection.update_hook(Some(
            move |action: Action, _: &str, table: &str, rowid: i64| {
                log.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(Change {
                        table: table.to_owned(),
                        rowid,
                        deleted: action == Action::SQLITE_DELETE,
                    });
            },
        ))?;
        let mut database = Self {
            connection,
            changes,
        };
        database.migrate_to(target)?;
        Ok(database)
    }

    /// Runs a local write command under BEGIN IMMEDIATE.
    ///
    /// All records belonging to one business action must be written inside
    /// this closure. Network calls must never occur inside it. Returning an
    /// error rolls the entire operation back.
    pub fn transaction<T, E>(
        &mut self,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<rusqlite::Error>,
    {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(E::from)?;
        let changes = || self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        changes().clear();
        let result = operation(&transaction)?;
        let touched = std::mem::take(&mut *changes());
        outbox::capture(&transaction, &touched).map_err(E::from)?;
        transaction.commit().map_err(E::from)?;
        Ok(result)
    }

    /// Writes records that another trusted copy already accepted: events from
    /// the central service, or this computer's own after a restore.
    ///
    /// Triggers guard how people change records, so they are off here; keys,
    /// uniqueness and checks still apply. Nothing is queued for sending. The
    /// caller must have verified where the records came from, and must rebuild
    /// and check derived totals before the business continues.
    pub fn replicate<T, E>(
        &mut self,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<rusqlite::Error>,
    {
        const TRIGGERS: DbConfig = DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER;
        self.connection
            .set_db_config(TRIGGERS, false)
            .map_err(E::from)?;
        let result = (|| {
            let transaction = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(E::from)?;
            transaction
                .execute_batch("PRAGMA defer_foreign_keys = ON;")
                .map_err(E::from)?;
            let result = operation(&transaction)?;
            transaction.commit().map_err(E::from)?;
            Ok(result)
        })();
        self.connection
            .set_db_config(TRIGGERS, true)
            .map_err(E::from)?;
        result
    }

    /// Provides read-only access to the connection for Rust domain services.
    /// Never forward this capability to the webview or a generic SQL command.
    pub fn read<T>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, rusqlite::Error>,
    ) -> Result<T, DatabaseError> {
        let _guard = ReadOnlyGuard::enable(&self.connection)?;
        Ok(operation(&self.connection)?)
    }

    /// Applies known migrations once and refuses changed or newer schemas.
    fn migrate_to(&mut self, target: i64) -> Result<(), DatabaseError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_supported_schema(&transaction)?;

        let has_migrations_table: i64 = transaction.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )?;
        if has_migrations_table == 0 {
            transaction.execute_batch(
                "CREATE TABLE schema_migrations (
                    version       INTEGER PRIMARY KEY NOT NULL CHECK (version > 0),
                    name          TEXT NOT NULL,
                    checksum      TEXT NOT NULL CHECK (length(checksum) = 64),
                    applied_at    TEXT NOT NULL
                ) STRICT;",
            )?;
        }

        // All pending migrations commit together or not at all.
        for &(version, name, sql) in MIGRATIONS {
            if version > target {
                break;
            }
            if recorded_checksum(&transaction, version)?.is_some() {
                continue; // verified by ensure_supported_schema above
            }
            transaction.execute_batch(sql)?;
            transaction.execute(
                "INSERT INTO schema_migrations (version, name, checksum, applied_at)
                 VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
                params![version, name, migration_checksum(sql)],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Runs SQLite integrity_check and foreign_key_check.
    pub fn integrity_check(&self) -> Result<IntegrityReport, DatabaseError> {
        let sqlite_version: String =
            self.connection
                .query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
        let cipher_version: String =
            self.connection
                .query_row("PRAGMA cipher_version", [], |row| row.get(0))?;
        let schema_version: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;

        let mut integrity_statement = self.connection.prepare("PRAGMA integrity_check")?;
        let integrity_messages = integrity_statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;

        let mut foreign_key_statement = self.connection.prepare("PRAGMA foreign_key_check")?;
        let foreign_key_violations = foreign_key_statement
            .query_map([], |_| Ok(()))?
            .collect::<Result<Vec<_>, _>>()?
            .len();

        Ok(IntegrityReport {
            sqlite_version,
            cipher_version,
            schema_version,
            integrity_messages,
            foreign_key_violations,
        })
    }

    /// Truncates the WAL after readers release it. Call before a clean shutdown
    /// or a controlled backup; never copy a live database file directly.
    pub fn checkpoint(&self) -> Result<(), DatabaseError> {
        let (busy, log_frames, checkpointed): (i64, i64, i64) =
            self.connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;
        if busy != 0 {
            return Err(DatabaseError::CheckpointBusy);
        }
        if log_frames < 0 || checkpointed < 0 {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: "WAL checkpoint unavailable; database is not in WAL mode".to_owned(),
            });
        }
        if log_frames != checkpointed {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: format!("incomplete WAL checkpoint ({checkpointed}/{log_frames} frames)"),
            });
        }
        Ok(())
    }

    /// Creates a consistent, encrypted SQLite backup using SQLite's online backup API.
    ///
    /// The caller must supply the active database key. The destination is never
    /// overwritten. A temporary file is verified before it is renamed into place.
    /// This is a low-level backup primitive; the host must separately protect the
    /// backup key for owner recovery and must never store that key beside the backup.
    pub fn backup_to(
        &self,
        destination_path: impl AsRef<Path>,
        backup_key: &[u8],
    ) -> Result<(), DatabaseError> {
        validate_key(backup_key)?;
        let destination_path = destination_path.as_ref();
        if destination_path.exists() {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: "backup destination already exists; refusing to overwrite it".to_owned(),
            });
        }

        let mut temporary_name = destination_path.as_os_str().to_os_string();
        temporary_name.push(".partial");
        let temporary_path = std::path::PathBuf::from(temporary_name);
        if temporary_path.exists() {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: "partial backup already exists; inspect it before retrying".to_owned(),
            });
        }

        // Reserve the temporary path so another process cannot replace it.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)?;

        let result = (|| {
            let mut target = Connection::open(&temporary_path)?;
            target.execute_batch("PRAGMA cipher_memory_security = ON;")?;
            apply_encryption_key(&target, backup_key)?;
            ensure_sqlcipher(&target)?;
            target.execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA synchronous = FULL;
                 PRAGMA journal_mode = DELETE;",
            )?;

            let backup = Backup::new(&self.connection, &mut target)?;
            // Pausing helps nobody: this connection writes nothing meanwhile.
            backup.run_to_completion(1024, Duration::ZERO, None)?;
            drop(backup);

            let cipher_version: String =
                target.query_row("PRAGMA cipher_version", [], |row| row.get(0))?;
            if cipher_version.trim().is_empty() {
                return Err(DatabaseError::SqlCipherUnavailable);
            }
            let integrity: Vec<String> = {
                let mut statement = target.prepare("PRAGMA integrity_check")?;
                statement
                    .query_map([], |row| row.get(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let foreign_key_violations: usize = {
                let mut statement = target.prepare("PRAGMA foreign_key_check")?;
                statement
                    .query_map([], |_| Ok(()))?
                    .collect::<Result<Vec<_>, _>>()?
                    .len()
            };
            if integrity.len() != 1
                || !integrity[0].eq_ignore_ascii_case("ok")
                || foreign_key_violations != 0
            {
                return Err(DatabaseError::IntegrityCheckFailed {
                    details: format!(
                        "backup verification failed: integrity={integrity:?}; foreign_key_violations={foreign_key_violations}"
                    ),
                });
            }
            drop(target);
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&temporary_path)?
                .sync_all()?;
            Ok(())
        })();

        if let Err(error) = result {
            let _ = std::fs::remove_file(&temporary_path);
            return Err(error);
        }
        if let Err(error) = std::fs::rename(&temporary_path, destination_path) {
            let _ = std::fs::remove_file(&temporary_path);
            return Err(DatabaseError::Io(error));
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64, DatabaseError> {
        Ok(self.connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?)
    }
}

/// SQLite reports itself ready to a second thread before SQLCipher's own start
/// has finished, and a key given in that moment is refused. So the first use in
/// this program happens alone, before any database is opened.
fn start_sqlcipher() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| drop(Connection::open_in_memory()));
}

/// Applies the key and every safety setting, and proves that the key fits.
fn harden(connection: &Connection, key: &[u8]) -> Result<(), DatabaseError> {
    // Enable SQLCipher memory sanitization before the key touches SQLite allocations.
    connection.execute_batch("PRAGMA cipher_memory_security = ON;")?;
    apply_encryption_key(connection, key)?;
    ensure_sqlcipher(connection)?;
    ensure_wal_safe_sqlite(connection)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DDL, false)?;
    connection.execute_batch(&format!(
        "PRAGMA foreign_keys = ON;
         PRAGMA recursive_triggers = ON;
         PRAGMA synchronous = FULL;
         PRAGMA secure_delete = ON;
         PRAGMA trusted_schema = OFF;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -65536;
         PRAGMA journal_size_limit = {JOURNAL_SIZE_LIMIT_BYTES};"
    ))?;

    // Force a read now so a wrong key fails during startup, not later.
    let _: i64 =
        connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;

    verify_runtime_pragmas(connection)
}

struct ReadOnlyGuard<'a> {
    connection: &'a Connection,
    previous_query_only: i64,
    /// Inside [`Database::steady`], whose moment must outlive one read.
    inside: bool,
}

impl<'a> ReadOnlyGuard<'a> {
    fn enable(connection: &'a Connection) -> Result<Self, DatabaseError> {
        let previous_query_only: i64 =
            connection.query_row("PRAGMA query_only", [], |row| row.get(0))?;
        connection.execute_batch("PRAGMA query_only = ON;")?;
        Ok(Self {
            inside: !connection.is_autocommit(),
            connection,
            previous_query_only,
        })
    }
}

impl Drop for ReadOnlyGuard<'_> {
    fn drop(&mut self) {
        if !self.inside && !self.connection.is_autocommit() {
            let _ = self.connection.execute_batch("ROLLBACK");
        }
        let restore = if self.previous_query_only != 0 {
            "PRAGMA query_only = ON;"
        } else {
            "PRAGMA query_only = OFF;"
        };
        let _ = self.connection.execute_batch(restore);
    }
}

fn ensure_supported_schema(connection: &Connection) -> Result<(), DatabaseError> {
    let has_migrations_table: i64 = connection.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |row| row.get(0),
    )?;
    if has_migrations_table == 0 {
        let existing_objects: i64 = connection.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )?;
        if existing_objects > 0 {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: "existing database is missing schema_migrations metadata".to_owned(),
            });
        }
        return Ok(());
    }

    let latest: i64 = connection.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if latest > LATEST_VERSION {
        return Err(DatabaseError::NewerSchemaVersion { version: latest });
    }

    for &(version, _, sql) in MIGRATIONS {
        if let Some(existing) = recorded_checksum(connection, version)?
            && existing != migration_checksum(sql)
        {
            return Err(DatabaseError::MigrationChecksumMismatch { version });
        }
    }
    Ok(())
}

fn recorded_checksum(
    connection: &Connection,
    version: i64,
) -> Result<Option<String>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT checksum FROM schema_migrations WHERE version = ?1",
            [version],
            |row| row.get(0),
        )
        .optional()
}

fn verify_runtime_pragmas(connection: &Connection) -> Result<(), DatabaseError> {
    let checks: [(&str, i64); 5] = [
        ("foreign_keys", 1),
        ("recursive_triggers", 1),
        ("synchronous", 2),
        ("secure_delete", 1),
        ("temp_store", 2),
    ];
    for (pragma, expected) in checks {
        let actual: i64 =
            connection.query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0))?;
        if actual != expected {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: format!("PRAGMA {pragma} expected {expected}, got {actual}"),
            });
        }
    }

    let mem_sec: String =
        connection.query_row("PRAGMA cipher_memory_security", [], |row| row.get(0))?;
    if mem_sec.trim() != "1" {
        return Err(DatabaseError::IntegrityCheckFailed {
            details: format!("PRAGMA cipher_memory_security expected 1, got {mem_sec}"),
        });
    }
    Ok(())
}

fn validate_key(key: &[u8]) -> Result<(), DatabaseError> {
    if key.len() != 32 {
        return Err(DatabaseError::InvalidKeyLength);
    }
    Ok(())
}

fn apply_encryption_key(connection: &Connection, key: &[u8]) -> Result<(), DatabaseError> {
    const KEY_PRAGMA_PREFIX: &str = "PRAGMA key = \"x'";
    const KEY_PRAGMA_SUFFIX: &str = "'\";";

    // The interpolation is safe: hex encoding can contain only [0-9a-f].
    // Zeroize both the hex buffer and pre-allocated PRAGMA string immediately.
    let hex_key = Zeroizing::new(hex::encode(key));
    let mut pragma = Zeroizing::new(String::with_capacity(
        KEY_PRAGMA_PREFIX.len() + hex_key.len() + KEY_PRAGMA_SUFFIX.len(),
    ));
    pragma.push_str(KEY_PRAGMA_PREFIX);
    pragma.push_str(&hex_key);
    pragma.push_str(KEY_PRAGMA_SUFFIX);
    // Do not propagate rusqlite::Error directly here; some variants carry the SQL text.
    connection
        .execute_batch(&pragma)
        .map_err(|_| DatabaseError::IntegrityCheckFailed {
            details: "failed to apply database encryption key".to_owned(),
        })?;
    Ok(())
}

fn ensure_sqlcipher(connection: &Connection) -> Result<(), DatabaseError> {
    let cipher_version: Result<String, _> =
        connection.query_row("PRAGMA cipher_version", [], |row| row.get(0));
    match cipher_version {
        Ok(version) if !version.trim().is_empty() => Ok(()),
        _ => Err(DatabaseError::SqlCipherUnavailable),
    }
}

fn parse_sqlite_version(actual: &str) -> Option<(u32, u32, u32)> {
    let mut parts = actual.split('.');
    let major = parse_numeric_component(parts.next()?)?;
    let minor = parse_numeric_component(parts.next()?)?;
    let patch = parse_numeric_component(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_numeric_component(part: &str) -> Option<u32> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse::<u32>().ok()
}

fn ensure_wal_safe_sqlite(connection: &Connection) -> Result<(), DatabaseError> {
    let actual: String = connection.query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
    match parse_sqlite_version(&actual) {
        Some(version) if version >= (3, 51, 3) => Ok(()),
        _ => Err(DatabaseError::SqliteVersionTooOld { actual }),
    }
}

fn migration_checksum(sql: &str) -> String {
    let digest = Sha256::digest(sql.as_bytes());
    hex::encode(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [0x5a; 32];

    #[test]
    fn rejects_non_32_byte_key() {
        let error = match Database::open_in_memory(&[1, 2, 3]) {
            Err(error) => error,
            Ok(_) => panic!("short encryption key unexpectedly succeeded"),
        };
        assert!(matches!(error, DatabaseError::InvalidKeyLength));
    }

    #[test]
    fn opens_encrypted_database_and_applies_migration_once() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        assert_eq!(database.schema_version().unwrap(), LATEST_VERSION);
        database.migrate_to(LATEST_VERSION).unwrap();
        assert_eq!(database.schema_version().unwrap(), LATEST_VERSION);

        let report = database.integrity_check().unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert!(!report.cipher_version.is_empty());
        assert!(!report.sqlite_version.is_empty());
    }

    #[test]
    fn transaction_rolls_back_all_writes_on_error() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        let result: Result<(), rusqlite::Error> = database.transaction(|transaction| {
            transaction.execute(
                "INSERT INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params!["must_rollback", "temporary", "2026-01-01T00:00:00Z"],
            )?;
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(result.is_err());

        let count: i64 = database
            .read(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM app_meta WHERE key = 'must_rollback'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn wrong_key_cannot_open_existing_database() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("encrypted.db");
        drop(Database::open(&path, &KEY).unwrap());

        let wrong_key = [0x33; 32];
        assert!(Database::open(&path, &wrong_key).is_err());
    }

    #[test]
    fn owner_bootstrap_is_atomic_and_active_business_requires_owner() {
        let mut database = Database::open_in_memory(&KEY).unwrap();

        database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO business (id, name, status, owner_user_id, created_at, updated_at)
                 VALUES (?1, ?2, 'provisioning', NULL, ?3, ?3)",
                params!["business-1", "Wholesale One", "2026-12-28T00:00:00Z"],
            )?;
            tx.execute(
                "INSERT INTO app_user (id, business_id, login, display_name, password_hash, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![
                    "owner-1",
                    "business-1",
                    "owner",
                    "Business Owner",
                    "argon2id-placeholder-for-test",
                    "2026-12-28T00:00:00Z"
                ],
            )?;
            tx.execute(
                "UPDATE business SET owner_user_id = ?1, status = 'active', updated_at = ?2 WHERE id = ?3",
                params!["owner-1", "2026-12-28T00:00:00Z", "business-1"],
            )?;
            Ok(())
        })
        .unwrap();

        let status: String = database
            .read(|connection| {
                connection.query_row(
                    "SELECT status FROM business WHERE id = 'business-1'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(status, "active");

        let direct_insert = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO business (id, name, status, owner_user_id, created_at, updated_at)
                 VALUES ('business-2', 'Invalid', 'active', NULL, '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(direct_insert.is_err());
    }

    #[test]
    fn tenant_tables_require_business_scope() {
        let database = Database::open_in_memory(&KEY).unwrap();
        let foreign_keys_enabled: i64 = database
            .read(|connection| connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0)))
            .unwrap();
        assert_eq!(foreign_keys_enabled, 1);
    }

    fn seed_active_business(database: &mut Database, business_id: &str, owner_id: &str) {
        let branch_id = format!("{business_id}-branch");
        let device_id = format!("{business_id}-device");
        let prefix = format!("{business_id}-H1");
        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO business (id, name, status, owner_user_id, created_at, updated_at)
                     VALUES (?1, ?2, 'provisioning', NULL, '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                    params![business_id, format!("Business {business_id}")],
                )?;
                tx.execute(
                    "INSERT INTO app_user (id, business_id, login, display_name, password_hash, created_at, updated_at)
                     VALUES (?1, ?2, 'owner', 'Owner', 'argon2id-test-hash', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                    params![owner_id, business_id],
                )?;
                tx.execute(
                    "UPDATE business SET owner_user_id = ?1, status = 'active' WHERE id = ?2",
                    params![owner_id, business_id],
                )?;
                tx.execute(
                    "INSERT INTO branch (id, business_id, code, name, created_at, updated_at)
                     VALUES (?1, ?2, 'MAIN', 'Main Branch', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                    params![branch_id, business_id],
                )?;
                tx.execute(
                    "INSERT INTO device (id, business_id, branch_id, kind, number_prefix, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 'hub', ?4, '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                    params![device_id, business_id, branch_id, prefix],
                )?;
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn runtime_security_pragmas_are_enabled() {
        let database = Database::open_in_memory(&KEY).unwrap();
        let (fk, rec, sync, sec_del, temp): (i64, i64, i64, i64, i64) = database
            .read(|c| {
                Ok((
                    c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?,
                    c.query_row("PRAGMA recursive_triggers", [], |r| r.get(0))?,
                    c.query_row("PRAGMA synchronous", [], |r| r.get(0))?,
                    c.query_row("PRAGMA secure_delete", [], |r| r.get(0))?,
                    c.query_row("PRAGMA temp_store", [], |r| r.get(0))?,
                ))
            })
            .unwrap();
        assert_eq!((fk, rec, sync, sec_del, temp), (1, 1, 2, 1, 2));

        let mem_sec: String = database
            .read(|c| c.query_row("PRAGMA cipher_memory_security", [], |r| r.get(0)))
            .unwrap();
        assert_eq!(mem_sec, "1");
    }

    #[test]
    fn rejects_insert_or_replace_on_immutable_tables() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");
        let h1 = [1u8; 32];
        let h2 = [2u8; 32];

        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO audit_log (id, business_id, device_id, actor_user_id, action, entity_type, occurred_at, hash)
                     VALUES ('a1', 'b1', 'b1-device', 'u1', 'original', 'sale', '2026-12-28T00:00:00Z', ?1)",
                    params![&h1[..]],
                )?;
                tx.execute(
                    "INSERT INTO inbox (event_id, business_id, origin_stream, epoch, seq, payload_hash, applied_at)
                     VALUES ('e1', 'b1', 's1', 1, 1, ?1, '2026-12-28T00:00:00Z')",
                    params![&h1[..]],
                )?;
                tx.execute(
                    "INSERT INTO command_receipt (command_id, business_id, device_id, user_id, request_hash, result_json, created_at)
                     VALUES ('c1', 'b1', 'b1-device', 'u1', ?1, '{\"ok\":true}', '2026-12-28T00:00:00Z')",
                    params![&h1[..]],
                )?;
                Ok(())
            })
            .unwrap();

        let audit_replace = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT OR REPLACE INTO audit_log (id, business_id, device_id, actor_user_id, action, entity_type, occurred_at, hash)
                 VALUES ('a1', 'b1', 'b1-device', 'u1', 'tampered', 'sale', '2026-12-28T00:00:00Z', ?1)",
                params![&h2[..]],
            )?;
            Ok(())
        });
        assert!(audit_replace.is_err());

        let inbox_replace = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT OR REPLACE INTO inbox (event_id, business_id, origin_stream, epoch, seq, payload_hash, applied_at)
                 VALUES ('e1', 'b1', 's1', 1, 1, ?1, '2026-12-28T00:00:00Z')",
                params![&h2[..]],
            )?;
            Ok(())
        });
        assert!(inbox_replace.is_err());

        let receipt_replace = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT OR REPLACE INTO command_receipt (command_id, business_id, device_id, user_id, request_hash, result_json, created_at)
                 VALUES ('c1', 'b1', 'b1-device', 'u1', ?1, '{\"tampered\":true}', '2026-12-28T00:00:00Z')",
                params![&h2[..]],
            )?;
            Ok(())
        });
        assert!(receipt_replace.is_err());

        let (action, receipt_json): (String, String) = database
            .read(|c| {
                Ok((
                    c.query_row("SELECT action FROM audit_log WHERE id = 'a1'", [], |r| {
                        r.get(0)
                    })?,
                    c.query_row(
                        "SELECT result_json FROM command_receipt WHERE command_id = 'c1'",
                        [],
                        |r| r.get(0),
                    )?,
                ))
            })
            .unwrap();
        assert_eq!(action, "original");
        assert_eq!(receipt_json, "{\"ok\":true}");
    }

    #[test]
    fn rejects_delete_and_identity_change_on_app_user() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");

        let delete_and_reinsert = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute("DELETE FROM app_user WHERE business_id = 'b1' AND id = 'u1'", [])?;
            tx.execute(
                "INSERT INTO app_user (id, business_id, login, display_name, password_hash, status, created_at, updated_at)
                 VALUES ('u1', 'b1', 'owner', 'Replaced', 'hash2', 'disabled', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(delete_and_reinsert.is_err());

        let id_change = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "UPDATE app_user SET id = 'u2' WHERE business_id = 'b1' AND id = 'u1'",
                [],
            )?;
            Ok(())
        });
        assert!(id_change.is_err());

        let status: String = database
            .read(|c| {
                c.query_row("SELECT status FROM app_user WHERE id = 'u1'", [], |r| {
                    r.get(0)
                })
            })
            .unwrap();
        assert_eq!(status, "active");
    }

    #[test]
    fn rejects_duplicate_inbox_stream_sequence() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");
        let h1 = [1u8; 32];
        let h2 = [2u8; 32];

        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO inbox (event_id, business_id, origin_stream, epoch, seq, payload_hash, applied_at)
                     VALUES ('e1', 'b1', 's1', 1, 1, ?1, '2026-12-28T00:00:00Z')",
                    params![&h1[..]],
                )?;
                Ok(())
            })
            .unwrap();

        let duplicate_seq = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO inbox (event_id, business_id, origin_stream, epoch, seq, payload_hash, applied_at)
                 VALUES ('e2', 'b1', 's1', 1, 1, ?1, '2026-12-28T00:00:00Z')",
                params![&h2[..]],
            )?;
            Ok(())
        });
        assert!(duplicate_seq.is_err());
    }

    #[test]
    fn protects_outbox_payload_while_allowing_delivery_state_updates() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");
        let h1 = [1u8; 32];

        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO outbox (event_id, business_id, stream_id, epoch, seq, event_type, schema_version, payload_json, payload_hash, created_at)
                     VALUES ('oe1', 'b1', 's1', 1, 1, 'sale.posted', 1, '{\"a\":1}', ?1, '2026-12-28T00:00:00Z')",
                    params![&h1[..]],
                )?;
                tx.execute(
                    "UPDATE outbox SET state = 'sending', attempts = 1, last_error = 'timeout' WHERE event_id = 'oe1'",
                    [],
                )?;
                Ok(())
            })
            .unwrap();

        let mutate_payload = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "UPDATE outbox SET payload_json = '{\"a\":999}' WHERE event_id = 'oe1'",
                [],
            )?;
            Ok(())
        });
        assert!(mutate_payload.is_err());

        let (state, payload): (String, String) = database
            .read(|c| {
                c.query_row(
                    "SELECT state, payload_json FROM outbox WHERE event_id = 'oe1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
            })
            .unwrap();
        assert_eq!(state, "sending");
        assert_eq!(payload, "{\"a\":1}");
    }

    #[test]
    fn rejects_newer_schema_without_mutating_journal_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let connection = Connection::open(&path).unwrap();
            apply_encryption_key(&connection, &KEY).unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE schema_migrations (
                        version INTEGER PRIMARY KEY NOT NULL,
                        name TEXT NOT NULL,
                        checksum TEXT NOT NULL,
                        applied_at TEXT NOT NULL
                     ) STRICT;
                     INSERT INTO schema_migrations VALUES (9999, 'future', '0000000000000000000000000000000000000000000000000000000000000000', '2026-12-28T00:00:00Z');",
                )
                .unwrap();
        }

        let error = match Database::open(&path, &KEY) {
            Err(error) => error,
            Ok(_) => panic!("newer schema unexpectedly opened"),
        };
        assert!(matches!(
            error,
            DatabaseError::NewerSchemaVersion { version: 9999 }
        ));

        let connection = Connection::open(&path).unwrap();
        apply_encryption_key(&connection, &KEY).unwrap();
        let mode: String = connection
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "delete");
    }

    #[test]
    fn rejects_unmanaged_non_empty_database_without_creating_schema_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unmanaged.db");
        {
            let connection = Connection::open(&path).unwrap();
            apply_encryption_key(&connection, &KEY).unwrap();
            connection
                .execute_batch("CREATE TABLE legacy (id INTEGER PRIMARY KEY);")
                .unwrap();
        }

        let error = match Database::open(&path, &KEY) {
            Err(error) => error,
            Ok(_) => panic!("unmanaged database unexpectedly opened"),
        };
        assert!(matches!(error, DatabaseError::IntegrityCheckFailed { .. }));

        let connection = Connection::open(&path).unwrap();
        apply_encryption_key(&connection, &KEY).unwrap();
        let has_migrations: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_migrations, 0);
    }

    #[test]
    fn rejects_migration_checksum_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tampered_checksum.db");
        drop(Database::open(&path, &KEY).unwrap());

        {
            let connection = Connection::open(&path).unwrap();
            apply_encryption_key(&connection, &KEY).unwrap();
            connection
                .execute(
                    "UPDATE schema_migrations SET checksum = ?1 WHERE version = 1",
                    ["0".repeat(64)],
                )
                .unwrap();
        }

        let error = match Database::open(&path, &KEY) {
            Err(error) => error,
            Ok(_) => panic!("checksum mismatch unexpectedly opened"),
        };
        assert!(matches!(
            error,
            DatabaseError::MigrationChecksumMismatch { version: 1 }
        ));
    }

    #[test]
    fn rejects_empty_zero_byte_database_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.db");
        std::fs::write(&path, []).unwrap();

        let error = match Database::open(&path, &KEY) {
            Err(error) => error,
            Ok(_) => panic!("0-byte database file unexpectedly initialized"),
        };
        assert!(matches!(error, DatabaseError::IntegrityCheckFailed { .. }));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    }

    #[test]
    fn read_enforces_query_only_and_cleans_up_dangling_transaction() {
        let mut database = Database::open_in_memory(&KEY).unwrap();

        let write_attempt = database.read(|c| {
            c.execute(
                "INSERT INTO app_meta (key, value, updated_at) VALUES ('bad', 'write', '2026-12-28T00:00:00Z')",
                [],
            )
        });
        assert!(write_attempt.is_err());

        database
            .read(|c| {
                c.execute_batch("BEGIN")?;
                Ok(())
            })
            .unwrap();

        // Subsequent write transaction must still succeed cleanly.
        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO app_meta (key, value, updated_at) VALUES ('good', 'write', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn checkpoint_rejects_non_wal_and_handles_wal_and_busy_reader() {
        let mem_db = Database::open_in_memory(&KEY).unwrap();
        assert!(mem_db.checkpoint().is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wal.db");
        let mut database = Database::open(&path, &KEY).unwrap();
        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO app_meta (key, value, updated_at) VALUES ('k1', 'v1', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        database.checkpoint().unwrap();

        // Hold an active read snapshot on a second connection to force CheckpointBusy.
        let reader = Connection::open(&path).unwrap();
        apply_encryption_key(&reader, &KEY).unwrap();
        reader.execute_batch("BEGIN").unwrap();
        let _: i64 = reader
            .query_row("SELECT count(*) FROM app_meta", [], |r| r.get(0))
            .unwrap();

        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO app_meta (key, value, updated_at) VALUES ('k2', 'v2', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(matches!(
            database.checkpoint(),
            Err(DatabaseError::CheckpointBusy)
        ));

        reader.execute_batch("COMMIT").unwrap();
        drop(reader);
        database.checkpoint().unwrap();
    }

    #[test]
    fn wrong_key_leaves_existing_database_intact_and_rejects_plaintext_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("encrypted.db");
        {
            let mut db = Database::open(&path, &KEY).unwrap();
            db.transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO app_meta (key, value, updated_at) VALUES ('saved', 'yes', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        }

        let wrong_key = [0x33; 32];
        assert!(Database::open(&path, &wrong_key).is_err());

        let reopened = Database::open(&path, &KEY).unwrap();
        let saved: String = reopened
            .read(|c| {
                c.query_row("SELECT value FROM app_meta WHERE key = 'saved'", [], |r| {
                    r.get(0)
                })
            })
            .unwrap();
        assert_eq!(saved, "yes");

        let plaintext_path = dir.path().join("plaintext.db");
        {
            let plain = Connection::open(&plaintext_path).unwrap();
            plain
                .execute_batch("CREATE TABLE plain_data (id INTEGER PRIMARY KEY);")
                .unwrap();
        }
        assert!(Database::open(&plaintext_path, &KEY).is_err());
    }

    #[test]
    fn online_backup_is_encrypted_verified_and_refuses_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("source.db");
        let backup_path = dir.path().join("backup.db");
        let mut database = Database::open(&source_path, &KEY).unwrap();
        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO app_meta (key, value, updated_at) VALUES ('backup-test', 'preserved', '2026-12-29T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();

        database.backup_to(&backup_path, &KEY).unwrap();
        let header = std::fs::read(&backup_path).unwrap();
        assert_ne!(&header[..15], b"SQLite format 3");

        let restored = Database::open(&backup_path, &KEY).unwrap();
        let value: String = restored
            .read(|connection| {
                connection.query_row(
                    "SELECT value FROM app_meta WHERE key = 'backup-test'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(value, "preserved");
        assert!(restored.integrity_check().unwrap().is_clean());
        assert!(database.backup_to(&backup_path, &KEY).is_err());

        let wrong_key = [0x55; 32];
        let second_backup = dir.path().join("wrong-key.db");
        database.backup_to(&second_backup, &wrong_key).unwrap();
        assert!(Database::open(&second_backup, &KEY).is_err());
        assert!(Database::open(&second_backup, &wrong_key).is_ok());
    }

    #[test]
    fn cross_tenant_foreign_key_reference_is_rejected() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");
        seed_active_business(&mut database, "b2", "u2");

        let cross_tenant_device = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO device (id, business_id, branch_id, kind, number_prefix, created_at, updated_at)
                 VALUES ('bad-dev', 'b1', 'b2-branch', 'terminal', 'T9', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(cross_tenant_device.is_err());

        let cross_tenant_audit = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO audit_log (id, business_id, device_id, actor_user_id, action, entity_type, occurred_at, hash)
                 VALUES ('bad-audit', 'b1', 'b1-device', 'u2', 'x', 'y', '2026-12-28T00:00:00Z', ?1)",
                params![&[1u8; 32][..]],
            )?;
            Ok(())
        });
        assert!(cross_tenant_audit.is_err());
    }

    #[test]
    fn user_role_partial_unique_indexes_distinguish_null_and_empty_branch_scope() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        seed_active_business(&mut database, "b1", "u1");

        database
            .transaction(|tx| -> Result<(), DatabaseError> {
                tx.execute(
                    "INSERT INTO role (id, business_id, name, created_at)
                     VALUES ('r1', 'b1', 'Owner', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO branch (id, business_id, code, name, created_at, updated_at)
                     VALUES ('', 'b1', 'EMPTY', 'Empty ID Branch', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO user_role (id, business_id, user_id, role_id, scope_branch_id, created_at)
                     VALUES ('ur1', 'b1', 'u1', 'r1', NULL, '2026-12-28T00:00:00Z')",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO user_role (id, business_id, user_id, role_id, scope_branch_id, created_at)
                     VALUES ('ur2', 'b1', 'u1', 'r1', '', '2026-12-28T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();

        let dup_null = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO user_role (id, business_id, user_id, role_id, scope_branch_id, created_at)
                 VALUES ('ur3', 'b1', 'u1', 'r1', NULL, '2026-12-28T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(dup_null.is_err());
    }

    #[test]
    fn sqlite_version_parser_is_strict() {
        assert_eq!(parse_sqlite_version("3.51.3"), Some((3, 51, 3)));
        assert_eq!(parse_sqlite_version("3.54.1"), Some((3, 54, 1)));
        assert_eq!(parse_sqlite_version("3.52"), None);
        assert_eq!(parse_sqlite_version("3.52.0-rc1"), None);
        assert_eq!(parse_sqlite_version("3.52.x"), None);
        assert_eq!(parse_sqlite_version("3.52.0.1"), None);
    }

    #[test]
    fn failed_commit_from_deferred_fk_rolls_back_cleanly() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        let commit_err = database.transaction(|tx| -> Result<(), DatabaseError> {
            tx.execute(
                "INSERT INTO business (id, name, status, owner_user_id, created_at, updated_at)
                 VALUES ('orphan', 'Orphan Biz', 'provisioning', 'missing-owner', '2026-12-28T00:00:00Z', '2026-12-28T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(commit_err.is_err());

        let count: i64 = database
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM business WHERE id = 'orphan'",
                    [],
                    |r| r.get(0),
                )
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    /// What an installation that never went past `version` has on disk.
    fn database_at(version: i64) -> Database {
        let connection = Connection::open_in_memory().unwrap();
        let database = Database::initialize(connection, &KEY, false, version).unwrap();
        assert_eq!(database.schema_version().unwrap(), version);
        database
    }

    #[test]
    fn an_upgrade_first_keeps_a_copy_of_the_old_database() {
        let dir = tempfile::tempdir().unwrap();
        let (path, copies) = (dir.path().join("business.db"), dir.path().join("copies"));
        drop(Database::initialize(Connection::open(&path).unwrap(), &KEY, true, 6).unwrap());
        let now = Database::open_keeping_copy(&path, &KEY, &copies).unwrap();
        assert_eq!(now.schema_version().unwrap(), LATEST_VERSION);
        drop(now);
        let copy = std::fs::read_dir(&copies)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let old = Database::initialize(Connection::open(&copy).unwrap(), &KEY, false, 0).unwrap();
        assert_eq!(old.schema_version().unwrap(), 6);
        drop(old);
        // Only an upgrade makes one; a new or current database does not.
        drop(Database::open_keeping_copy(&path, &KEY, &copies).unwrap());
        drop(Database::open_keeping_copy(dir.path().join("new.db"), &KEY, &copies).unwrap());
        assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 1);

        // Without room for the copy, nothing is changed.
        let blocked = dir.path().join("blocked.db");
        drop(Database::initialize(Connection::open(&blocked).unwrap(), &KEY, true, 6).unwrap());
        std::fs::write(dir.path().join("file"), b"x").unwrap();
        assert!(Database::open_keeping_copy(&blocked, &KEY, dir.path().join("file")).is_err());
        let same =
            Database::initialize(Connection::open(&blocked).unwrap(), &KEY, true, 0).unwrap();
        assert_eq!(same.schema_version().unwrap(), 6);
    }

    #[test]
    fn upgrades_a_foundation_only_database_and_keeps_its_data() {
        let mut database = database_at(1);
        database
            .connection
            .execute_batch("INSERT INTO app_meta VALUES ('kept', 'yes', 'x');")
            .unwrap();
        database.migrate_to(LATEST_VERSION).unwrap();
        assert_eq!(database.schema_version().unwrap(), LATEST_VERSION);
        let kept: String = database
            .read(|c| {
                c.query_row("SELECT value FROM app_meta WHERE key='kept'", [], |r| {
                    r.get(0)
                })
            })
            .unwrap();
        assert_eq!(kept, "yes");
        assert!(database.integrity_check().unwrap().is_clean());
    }

    #[test]
    fn upgrades_a_milestone_4_business_with_its_history_and_staff_roles() {
        let mut database = database_at(3);
        database.connection.execute_batch(
                    "INSERT INTO business (id, name, created_at, updated_at) VALUES ('b', 'Biz', 'x', 'x');
                     INSERT INTO app_user (id, business_id, login, display_name, password_hash, created_at, updated_at)
                       VALUES ('u', 'b', 'owner', 'Owner', 'x', 'x', 'x');
                     INSERT INTO branch (id, business_id, code, name, created_at, updated_at)
                       VALUES ('br', 'b', 'MAIN', 'Main', 'x', 'x');
                     INSERT INTO device (id, business_id, branch_id, kind, number_prefix, created_at, updated_at)
                       VALUES ('d', 'b', 'br', 'hub', 'MAIN', 'x', 'x');
                     INSERT INTO role (id, business_id, name, is_system, created_at) VALUES
                       ('o', 'b', 'Owner', 1, 'x'), ('s', 'b', 'Seller', 0, 'x'), ('c', 'b', 'Our own role', 0, 'x');
                     INSERT INTO role_permission VALUES ('b', 's', 'employee.view');
                     INSERT INTO audit_log (id, business_id, branch_id, device_id, actor_user_id, action, entity_type, occurred_at, hash)
                       VALUES ('a', 'b', 'br', 'd', 'u', 'role.created', 'role', 'x', zeroblob(32));").unwrap();
        database.migrate_to(LATEST_VERSION).unwrap();
        let permissions = |role: &str| -> Vec<String> {
            database
                .read(|c| {
                    c.prepare(
                        "SELECT permission_code FROM role_permission WHERE role_id=?1 ORDER BY 1",
                    )?
                    .query_map([role], |r| r.get(0))?
                    .collect()
                })
                .unwrap()
        };
        assert_eq!(
            permissions("s"),
            [
                "customer.create",
                "customer.view",
                "employee.view",
                "price.view",
                "product.view",
                "sale.create",
                "sale.post",
                "sale.view",
                "stock.view"
            ]
        );
        assert!(permissions("o").is_empty() && permissions("c").is_empty());
        let audit: i64 = database
            .read(|c| {
                c.query_row("SELECT count(*) FROM audit_log WHERE id='a'", [], |r| {
                    r.get(0)
                })
            })
            .unwrap();
        assert_eq!(audit, 1);
        assert!(database.integrity_check().unwrap().is_clean());
    }

    #[test]
    fn upgrades_milestone_5_without_restoring_permissions_the_owner_removed() {
        let mut database = database_at(4);
        database.connection.execute_batch(
                    "INSERT INTO business (id, name, created_at, updated_at) VALUES ('b', 'Biz', 'x', 'x');
                     INSERT INTO role (id, business_id, name, is_system, created_at) VALUES ('c', 'b', 'Cashier', 0, 'x');
                     INSERT INTO role_permission VALUES ('b', 'c', 'product.view');").unwrap();
        database.migrate_to(LATEST_VERSION).unwrap();
        let codes: Vec<String> = database
            .read(|c| {
                c.prepare("SELECT permission_code FROM role_permission ORDER BY 1")?
                    .query_map([], |r| r.get(0))?
                    .collect()
            })
            .unwrap();
        // price.view was a Milestone 5 default; its absence was the owner's choice.
        assert_eq!(
            codes,
            [
                "cash.close",
                "cash.open",
                "customer.view",
                "expense.create",
                "payment.receive",
                "product.view",
                "sale.post",
                "sale.view"
            ]
        );
        assert!(database.integrity_check().unwrap().is_clean());
    }

    #[test]
    fn upgrading_puts_earlier_payments_into_the_cash_ledger() {
        let mut database = database_at(7);
        database.connection.execute_batch(
                    "INSERT INTO business (id, name, created_at, updated_at) VALUES ('b', 'Biz', 'x', 'x');
                     INSERT INTO app_user (id, business_id, login, display_name, password_hash, created_at, updated_at)
                       VALUES ('u', 'b', 'owner', 'Owner', 'x', 'x', 'x');
                     INSERT INTO branch (id, business_id, code, name, created_at, updated_at)
                       VALUES ('br', 'b', 'MAIN', 'Main', 'x', 'x'), ('b2', 'b', 'TWO', 'Two', 'x', 'x');
                     INSERT INTO device (id, business_id, branch_id, kind, number_prefix, created_at, updated_at)
                       VALUES ('d', 'b', 'br', 'hub', 'MAIN', 'x', 'x');
                     INSERT INTO payment (id, business_id, branch_id, device_id, direction, doc_number, method, currency, amount_minor, created_by, created_at, business_date)
                       VALUES ('p1', 'b', 'br', 'd', 'in', 'P1', 'mobile_money', 'TZS', 900, 'u', '1', '2026-01-01'),
                              ('p2', 'b', 'br', 'd', 'out', 'P2', 'cash', 'TZS', 300, 'u', '2', '2026-01-02'),
                              ('p3', 'b', 'b2', 'd', 'in', 'P3', 'cash', 'TZS', 500, 'u', '3', '2026-01-03');
                     INSERT INTO payment_reversal VALUES ('r', 'b', 'p3', 'Mistake', 'u', '4', '2026-01-04');").unwrap();
        database.migrate_to(LATEST_VERSION).unwrap();
        let held: Vec<(String, String, i64)> = database
            .read(|c| {
                c.prepare("SELECT branch_id, kind, balance_minor FROM money_account_balance ORDER BY 1, 2")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect()
            })
            .unwrap();
        let expected = [
            ("b2", "bank", 0),
            ("b2", "cash", 0),
            ("b2", "mobile_money", 0),
            ("br", "bank", 0),
            // Cash was refunded that nobody had recorded as received.
            ("br", "cash", -300),
            ("br", "mobile_money", 900),
        ]
        .map(|(b, k, v)| (b.to_owned(), k.to_owned(), v));
        assert_eq!(held, expected);
        let entries: i64 = database
            .read(|c| c.query_row("SELECT count(*) FROM cash_entry", [], |r| r.get(0)))
            .unwrap();
        assert_eq!(entries, 4);
        // New branches get their accounts too.
        database
            .transaction::<_, rusqlite::Error>(|tx| {
                tx.execute_batch("INSERT INTO branch (id, business_id, code, name, created_at, updated_at) VALUES ('b3', 'b', 'NEW', 'New', 'x', 'x');")?;
                assert_eq!(tx.query_row("SELECT count(*) FROM money_account WHERE branch_id='b3'", [], |r| r.get::<_, i64>(0))?, 3);
                assert!(tx.execute("UPDATE cash_entry SET amount_minor=1", []).is_err());
                Ok(())
            })
            .unwrap();
        assert!(database.integrity_check().unwrap().is_clean());
    }

    #[test]
    fn every_table_is_shared_branch_owned_or_local() {
        let database = Database::open_in_memory(&KEY).unwrap();
        let mut tables: Vec<String> = database
            .read(|c| {
                c.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY 1")?
                    .query_map([], |r| r.get(0))?
                    .collect()
            })
            .unwrap();
        let mut known: Vec<&str> = [
            &outbox::SHARED_TABLES[..],
            &outbox::BRANCH_TABLES[..],
            &outbox::LOCAL_TABLES[..],
        ]
        .concat();
        known.sort_unstable();
        tables.sort_unstable();
        assert_eq!(tables, known, "decide whether a new table is synced");
    }

    #[test]
    fn replication_turns_triggers_off_only_for_itself() {
        let mut database = Database::open_in_memory(&KEY).unwrap();
        let failed: Result<(), rusqlite::Error> = database.replicate(|tx| {
            tx.execute("INSERT INTO unit VALUES ('u','nobody','A','a','x','x')", [])?;
            Ok(())
        });
        assert!(failed.is_err(), "keys are still checked at the end");
        let enabled = database
            .connection
            .db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)
            .unwrap();
        assert!(enabled);
    }

    /// A second connection sees one moment while the first goes on writing.
    #[test]
    fn long_reading_beside_the_work_is_steady_and_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("business.db");
        let mut db = Database::open(&path, &KEY).unwrap();
        let note = |db: &mut Database, key: &str| {
            db.transaction(|tx| {
                tx.execute(
                    "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,'','')",
                    [key],
                )
            })
            .unwrap();
        };
        let count = |db: &Database| -> i64 {
            db.read(|c| c.query_row("SELECT count(*) FROM app_meta", [], |r| r.get(0)))
                .unwrap()
        };
        note(&mut db, "one");
        let beside = Database::open_beside(&path, &KEY).unwrap();
        let copy = dir.path().join("copy.db");
        beside
            .steady(|beside| {
                assert_eq!(count(beside), 1);
                note(&mut db, "two");
                assert_eq!(count(beside), 1);
                beside.backup_to(&copy, &KEY).unwrap();
                assert!(beside.integrity_check().unwrap().is_clean());
            })
            .unwrap();
        assert_eq!(count(&beside), 2);
        assert_eq!(count(&Database::open(&copy, &KEY).unwrap()), 1);
        let mut beside = beside;
        assert!(
            beside
                .transaction(|tx| tx.execute("DELETE FROM app_meta", []))
                .is_err()
        );
        assert!(Database::open_beside(&path, &[9; 32]).is_err());
        assert!(Database::open_beside(dir.path().join("none.db"), &KEY).is_err());
    }

    /// The complete check is skipped at the start only after a recent good one.
    #[test]
    fn a_file_found_sound_lately_opens_without_a_second_check() {
        let mut db = Database::open_in_memory(&KEY).unwrap();
        for (value, lately) in [
            ("strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 hour')", true),
            ("strftime('%Y-%m-%dT%H:%M:%fZ','now','-3 days')", false),
            ("strftime('%Y-%m-%dT%H:%M:%fZ','now','+1 day')", false),
            ("''", false),
        ] {
            db.transaction(|tx| {
                tx.execute(
                    &format!(
                        "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,{value},'')
                         ON CONFLICT(key) DO UPDATE SET value=excluded.value"
                    ),
                    [FOUND_SOUND],
                )
            })
            .unwrap();
            assert_eq!(db.checked_lately().unwrap(), lately, "{value}");
        }
    }
}
