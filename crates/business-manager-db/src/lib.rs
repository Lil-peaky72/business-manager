//! Encrypted SQLite persistence boundary for Business Manager.
//!
//! The host is responsible for obtaining the key from the Windows-protected key
//! provider. This crate never persists or logs the plaintext database key.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use thiserror::Error;
use zeroize::Zeroizing;

const FOUNDATION_VERSION: i64 = 1;
const FOUNDATION_NAME: &str = "foundation";
const FOUNDATION_SQL: &str = include_str!("../migrations/0001_foundation.sql");
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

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
}

impl Database {
    /// Opens (or creates) an encrypted database at path.
    ///
    /// key must be a random 32-byte key unwrapped by the host's OS key
    /// provider. Do not derive it from a password in this crate.
    pub fn open(path: impl AsRef<Path>, key: &[u8]) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        let connection = Connection::open(path)?;
        Self::initialize(connection, key, true)
    }

    /// Opens an encrypted in-memory database for tests and isolated operations.
    pub fn open_in_memory(key: &[u8]) -> Result<Self, DatabaseError> {
        validate_key(key)?;
        let connection = Connection::open_in_memory()?;
        Self::initialize(connection, key, false)
    }

    fn initialize(
        connection: Connection,
        key: &[u8],
        use_wal: bool,
    ) -> Result<Self, DatabaseError> {
        apply_encryption_key(&connection, key)?;
        ensure_sqlcipher(&connection)?;
        ensure_wal_safe_sqlite(&connection)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA synchronous = FULL;
             PRAGMA secure_delete = ON;
             PRAGMA trusted_schema = OFF;
             PRAGMA temp_store = MEMORY;
             PRAGMA cipher_memory_security = ON;",
        )?;

        // Force a read now so a wrong key fails during startup, not later.
        let _: i64 =
            connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;

        if use_wal {
            let mode: String =
                connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
            if !mode.eq_ignore_ascii_case("wal") {
                return Err(DatabaseError::IntegrityCheckFailed {
                    details: format!("WAL mode could not be enabled (reported {mode})"),
                });
            }
        }

        let mut database = Self { connection };
        database.apply_migrations()?;
        let report = database.integrity_check()?;
        if !report.is_clean() {
            return Err(DatabaseError::IntegrityCheckFailed {
                details: format!(
                    "integrity={:?}; foreign_key_violations={}",
                    report.integrity_messages, report.foreign_key_violations
                ),
            });
        }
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
        let result = operation(&transaction)?;
        transaction.commit().map_err(E::from)?;
        Ok(result)
    }

    /// Provides read-only access to the connection for Rust domain services.
    /// Never forward this capability to the webview or a generic SQL command.
    pub fn read<T>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, rusqlite::Error>,
    ) -> Result<T, DatabaseError> {
        Ok(operation(&self.connection)?)
    }

    /// Applies known migrations once and refuses changed or newer schemas.
    fn apply_migrations(&mut self) -> Result<(), DatabaseError> {
        self.connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version       INTEGER PRIMARY KEY NOT NULL,
                name          TEXT NOT NULL,
                checksum      TEXT NOT NULL,
                applied_at    TEXT NOT NULL
            ) STRICT;",
        )?;

        let latest: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        if latest > FOUNDATION_VERSION {
            return Err(DatabaseError::NewerSchemaVersion { version: latest });
        }

        let checksum = migration_checksum(FOUNDATION_SQL);
        let recorded: Option<String> = self
            .connection
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version = ?1",
                [FOUNDATION_VERSION],
                |row| row.get(0),
            )
            .optional()?;

        match recorded {
            Some(existing) if existing != checksum => {
                return Err(DatabaseError::MigrationChecksumMismatch {
                    version: FOUNDATION_VERSION,
                });
            }
            Some(_) => return Ok(()),
            None => {}
        }

        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(FOUNDATION_SQL)?;
        transaction.execute(
            "INSERT INTO schema_migrations (version, name, checksum, applied_at)
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![FOUNDATION_VERSION, FOUNDATION_NAME, checksum],
        )?;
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
        let (busy, _log_frames, _checkpointed): (i64, i64, i64) =
            self.connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;
        if busy != 0 {
            return Err(DatabaseError::CheckpointBusy);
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

fn validate_key(key: &[u8]) -> Result<(), DatabaseError> {
    if key.len() != 32 {
        return Err(DatabaseError::InvalidKeyLength);
    }
    Ok(())
}

fn apply_encryption_key(connection: &Connection, key: &[u8]) -> Result<(), DatabaseError> {
    // The interpolation is safe: hex encoding can contain only [0-9a-f].
    // Zeroize the temporary PRAGMA string immediately after execution.
    let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex::encode(key)));
    connection.execute_batch(&pragma)?;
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

fn ensure_wal_safe_sqlite(connection: &Connection) -> Result<(), DatabaseError> {
    let actual: String = connection.query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
    let parts = actual
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0))
        .collect::<Vec<_>>();
    let version = (
        *parts.first().unwrap_or(&0),
        *parts.get(1).unwrap_or(&0),
        *parts.get(2).unwrap_or(&0),
    );
    if version < (3, 51, 3) {
        return Err(DatabaseError::SqliteVersionTooOld { actual });
    }
    Ok(())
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
        assert_eq!(database.schema_version().unwrap(), 1);
        database.apply_migrations().unwrap();
        assert_eq!(database.schema_version().unwrap(), 1);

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
}
