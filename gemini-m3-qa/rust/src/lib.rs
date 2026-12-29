use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// INTEGRATION POINT: Replace or wrap this adapter with Business Manager's
/// real SQLCipher connection opener, key-provider, and migration runner.
#[derive(Debug, Error)]
pub enum QaDbError {
    #[error("missing database file at {0}")]
    MissingDatabase(PathBuf),
    #[error("missing or empty encryption key")]
    MissingKey,
    #[error("invalid encryption key or unreadable database")]
    InvalidKeyOrCorrupt,
    #[error("unsupported schema version: got {found}, max supported {supported}")]
    UnsupportedSchema { found: i64, supported: i64 },
    #[error("migration checksum mismatch for version {version}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        version: i64,
        expected: String,
        actual: String,
    },
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug)]
pub struct MigrationSpec {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
    pub expected_sha256: Option<&'static str>,
}

pub fn sha256_hex(sql: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(sql.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn open_sqlcipher(
    path: &Path,
    key: Option<&str>,
    create_if_missing: bool,
) -> Result<Connection, QaDbError> {
    let key = key.map(str::trim).filter(|k| !k.is_empty()).ok_or(QaDbError::MissingKey)?;

    if !create_if_missing && !path.exists() {
        return Err(QaDbError::MissingDatabase(path.to_path_buf()));
    }

    let conn = Connection::open(path)?;
    let escaped_key = key.replace('\'', "''");
    conn.execute_batch(&format!(
        "PRAGMA key = '{escaped_key}';
         PRAGMA cipher_compatibility = 4;
         PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;"
    ))?;

    let check: Result<i64, rusqlite::Error> =
        conn.query_row("SELECT count(*) FROM sqlite_master;", [], |r| r.get(0));
    match check {
        Ok(_) => Ok(conn),
        Err(_) => Err(QaDbError::InvalidKeyOrCorrupt),
    }
}

pub fn run_migrations(
    conn: &Connection,
    migrations: &[MigrationSpec],
    max_supported_version: i64,
) -> Result<(), QaDbError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _qa_schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            checksum TEXT NOT NULL
        );",
    )?;

    let current_max: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM _qa_schema_migrations;",
        [],
        |r| r.get(0),
    )?;

    if current_max > max_supported_version {
        return Err(QaDbError::UnsupportedSchema {
            found: current_max,
            supported: max_supported_version,
        });
    }

    for m in migrations {
        if m.version > max_supported_version {
            return Err(QaDbError::UnsupportedSchema {
                found: m.version,
                supported: max_supported_version,
            });
        }
        let actual_hash = sha256_hex(m.sql);
        if let Some(expected) = m.expected_sha256 {
            if actual_hash != expected {
                return Err(QaDbError::ChecksumMismatch {
                    version: m.version,
                    expected: expected.to_string(),
                    actual: actual_hash,
                });
            }
        }

        let existing: Option<String> = conn
            .query_row(
                "SELECT checksum FROM _qa_schema_migrations WHERE version = ?1;",
                params![m.version],
                |r| r.get(0),
            )
            .ok();

        match existing {
            Some(stored_hash) if stored_hash != actual_hash => {
                return Err(QaDbError::ChecksumMismatch {
                    version: m.version,
                    expected: stored_hash,
                    actual: actual_hash,
                });
            }
            Some(_) => continue,
            None => {
                let tx = conn.unchecked_transaction()?;
                tx.execute_batch(m.sql)?;
                tx.execute(
                    "INSERT INTO _qa_schema_migrations (version, name, checksum) VALUES (?1, ?2, ?3);",
                    params![m.version, m.name, actual_hash],
                )?;
                tx.commit()?;
            }
        }
    }

    Ok(())
}

pub fn integrity_check_ok(conn: &Connection) -> Result<bool, QaDbError> {
    let status: String = conn.query_row("PRAGMA integrity_check;", [], |r| r.get(0))?;
    Ok(status.eq_ignore_ascii_case("ok"))
}

pub fn wal_checkpoint_truncate(conn: &Connection) -> Result<(), QaDbError> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

pub fn file_starts_with_plaintext_sqlite_header(path: &Path) -> Result<bool, QaDbError> {
    let bytes = fs::read(path)?;
    Ok(bytes.starts_with(b"SQLite format 3\0"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupStatus {
    Ready,
    NeedsSetup,
    Failed { code: &'static str, message: String },
}

/// INTEGRATION POINT: Mockable startup adapter representing Tauri bootstrap.
pub trait StartupAdapter {
    fn key_available(&self) -> bool;
    fn db_exists(&self) -> bool;
    fn open_and_migrate(&self) -> Result<(), String>;
    fn allow_silent_recreate(&self) -> bool {
        false
    }
}

pub fn run_startup_sequence(adapter: &dyn StartupAdapter) -> StartupStatus {
    if !adapter.key_available() {
        return StartupStatus::Failed {
            code: "KEY_PROVIDER_UNAVAILABLE",
            message: "Encryption key could not be retrieved from OS credential store.".into(),
        };
    }

    if !adapter.db_exists() {
        if adapter.allow_silent_recreate() {
            return StartupStatus::Failed {
                code: "UNSAFE_RECREATE_BLOCKED",
                message: "Silent database recreation is disabled by policy.".into(),
            };
        }
        return StartupStatus::NeedsSetup;
    }

    match adapter.open_and_migrate() {
        Ok(()) => StartupStatus::Ready,
        Err(_) => StartupStatus::Failed {
            code: "DB_INIT_FAILED",
            message: "Local database could not be initialized. Retry or inspect diagnostics.".into(),
        },
    }
}
