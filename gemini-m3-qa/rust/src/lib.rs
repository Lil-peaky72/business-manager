use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum QaDbError {
    #[error("database file is missing: {0}")]
    MissingDatabase(PathBuf),
    #[error("encryption key is missing")]
    MissingKey,
    #[error("database cannot be opened with the supplied key or is corrupt")]
    InvalidKeyOrCorrupt,
    #[error("schema version {found} is newer than supported version {supported}")]
    UnsupportedSchema { found: i64, supported: i64 },
    #[error("migration checksum mismatch at version {version}")]
    ChecksumMismatch { version: i64 },
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

#[derive(Clone, Debug)]
pub struct MigrationSpec {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
    pub expected_sha256: Option<&'static str>,
}

pub fn sha256_hex(sql: &str) -> String {
    format!("{:x}", Sha256::digest(sql.as_bytes()))
}

pub fn open_sqlcipher(path: &Path, key: Option<&str>, create: bool) -> Result<Connection, QaDbError> {
    let key = key.map(str::trim).filter(|value| !value.is_empty()).ok_or(QaDbError::MissingKey)?;
    if !create && !path.exists() {
        return Err(QaDbError::MissingDatabase(path.to_path_buf()));
    }

    let conn = Connection::open(path)?;
    let escaped = key.replace('\'', "''");
    conn.execute_batch(&format!(
        "PRAGMA key = '{escaped}';\nPRAGMA cipher_compatibility = 4;\nPRAGMA foreign_keys = ON;\nPRAGMA journal_mode = WAL;"
    ))?;

    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get::<_, i64>(0))
        .map_err(|_| QaDbError::InvalidKeyOrCorrupt)?;
    Ok(conn)
}

pub fn run_migrations(
    conn: &mut Connection,
    migrations: &[MigrationSpec],
    max_supported_version: i64,
) -> Result<(), QaDbError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _qa_schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            checksum TEXT NOT NULL
        );"
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM _qa_schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current > max_supported_version {
        return Err(QaDbError::UnsupportedSchema { found: current, supported: max_supported_version });
    }

    for migration in migrations {
        if migration.version > max_supported_version {
            return Err(QaDbError::UnsupportedSchema {
                found: migration.version,
                supported: max_supported_version,
            });
        }

        let actual = sha256_hex(migration.sql);
        if migration.expected_sha256.is_some_and(|expected| expected != actual.as_str()) {
            return Err(QaDbError::ChecksumMismatch { version: migration.version });
        }

        let stored: Option<String> = conn.query_row(
            "SELECT checksum FROM _qa_schema_migrations WHERE version = ?1",
            params![migration.version],
            |row| row.get(0),
        ).optional()?;

        match stored {
            Some(value) if value != actual => {
                return Err(QaDbError::ChecksumMismatch { version: migration.version });
            }
            Some(_) => {}
            None => {
                let tx = conn.transaction()?;
                tx.execute_batch(migration.sql)?;
                tx.execute(
                    "INSERT INTO _qa_schema_migrations (version, name, checksum) VALUES (?1, ?2, ?3)",
                    params![migration.version, migration.name, actual],
                )?;
                tx.commit()?;
            }
        }
    }
    Ok(())
}

pub fn integrity_check_ok(conn: &Connection) -> Result<bool, QaDbError> {
    let status: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    Ok(status.eq_ignore_ascii_case("ok"))
}

pub fn wal_checkpoint_truncate(conn: &Connection) -> Result<(), QaDbError> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    Ok(())
}

pub fn file_has_plaintext_sqlite_header(path: &Path) -> Result<bool, std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut header = [0_u8; 16];
    use std::io::Read;
    let count = file.read(&mut header)?;
    Ok(count == header.len() && &header == b"SQLite format 3\0")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupStatus {
    Ready,
    NeedsSetup,
    RecoveryRequired,
    Failed { code: &'static str },
}

pub trait StartupAdapter {
    fn key_available(&self) -> bool;
    fn database_exists(&self) -> bool;
    fn is_first_run(&self) -> bool;
    fn open_and_migrate(&self) -> Result<(), String>;
}

pub fn run_startup_sequence(adapter: &dyn StartupAdapter) -> StartupStatus {
    if !adapter.key_available() {
        return StartupStatus::Failed { code: "KEY_PROVIDER_UNAVAILABLE" };
    }
    if !adapter.database_exists() {
        return if adapter.is_first_run() {
            StartupStatus::NeedsSetup
        } else {
            StartupStatus::RecoveryRequired
        };
    }
    match adapter.open_and_migrate() {
        Ok(()) => StartupStatus::Ready,
        Err(_) => StartupStatus::Failed { code: "DB_INIT_FAILED" },
    }
}
