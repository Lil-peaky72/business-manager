use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// STANDALONE QA ADAPTER: Not connected to Business Manager's production Tauri commands.
#[derive(Debug, Error)]
pub enum RecoveryQaError {
    #[error("missing database file at {0}")]
    MissingDatabase(PathBuf),
    #[error("missing or empty encryption key")]
    MissingKey,
    #[error("encryption key provider unavailable or denied")]
    KeyProviderUnavailable,
    #[error("invalid encryption key or unreadable database")]
    InvalidKeyOrCorrupt,
    #[error("backup file missing at {0}")]
    MissingBackup(PathBuf),
    #[error("a backup already exists at {0}")]
    BackupExists(PathBuf),
    #[error("backup file is truncated or incomplete")]
    IncompleteBackup,
    #[error("backup checksum mismatch or corrupted payload")]
    CorruptBackup,
    #[error("silent empty-database recreation is blocked by recovery policy")]
    SilentRecreateBlocked,
    #[error("database schema version {0} is newer than this build supports")]
    UnsupportedSchema(i64),
    #[error("migration failed at version {version}: {reason}")]
    MigrationFailed { version: i64, reason: String },
    #[error("migration checksum mismatch at version {version}: expected {expected}, got {actual}")]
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupOutcome {
    Ready,
    RecoveryRequired { code: &'static str, detail: String },
}

pub trait RecoveryKeyProvider {
    fn resolve_key(&self) -> Result<String, RecoveryQaError>;
}

pub struct StaticKeyProvider(pub Option<String>);

impl RecoveryKeyProvider for StaticKeyProvider {
    fn resolve_key(&self) -> Result<String, RecoveryQaError> {
        match &self.0 {
            Some(k) if !k.trim().is_empty() => Ok(k.clone()),
            _ => Err(RecoveryQaError::MissingKey),
        }
    }
}

pub struct UnavailableKeyProvider;

impl RecoveryKeyProvider for UnavailableKeyProvider {
    fn resolve_key(&self) -> Result<String, RecoveryQaError> {
        Err(RecoveryQaError::KeyProviderUnavailable)
    }
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn sha256_sql(sql: &str) -> String {
    sha256_bytes(sql.as_bytes())
}

pub fn open_sqlcipher(
    path: &Path,
    key: Option<&str>,
    create_if_missing: bool,
) -> Result<Connection, RecoveryQaError> {
    let key = key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or(RecoveryQaError::MissingKey)?;

    if !create_if_missing && !path.exists() {
        return Err(RecoveryQaError::MissingDatabase(path.to_path_buf()));
    }

    let conn = Connection::open(path)?;
    let escaped = key.replace('\'', "''");
    conn.execute_batch(&format!(
        "PRAGMA key = '{escaped}';
         PRAGMA cipher_compatibility = 4;
         PRAGMA foreign_keys = ON;"
    ))?;

    let check: Result<i64, rusqlite::Error> =
        conn.query_row("SELECT count(*) FROM sqlite_master;", [], |r| r.get(0));
    match check {
        Ok(_) => {
            // Only after the key is proven: this is the first write.
            conn.execute_batch("PRAGMA journal_mode = WAL;")?;
            Ok(conn)
        }
        Err(_) => Err(RecoveryQaError::InvalidKeyOrCorrupt),
    }
}

pub fn integrity_check_ok(conn: &Connection) -> Result<bool, RecoveryQaError> {
    let status: String = conn.query_row("PRAGMA integrity_check;", [], |r| r.get(0))?;
    Ok(status.eq_ignore_ascii_case("ok"))
}

pub fn wal_checkpoint_truncate(conn: &Connection) -> Result<(), RecoveryQaError> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

pub fn is_plaintext_sqlite_header(path: &Path) -> Result<bool, RecoveryQaError> {
    let bytes = fs::read(path)?;
    Ok(bytes.starts_with(b"SQLite format 3\0"))
}

pub fn run_migrations(
    conn: &Connection,
    migrations: &[MigrationSpec],
) -> Result<(), RecoveryQaError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _qa_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            checksum TEXT NOT NULL
        );",
    )?;

    let applied: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM _qa_migrations;",
        [],
        |r| r.get(0),
    )?;
    let newest = migrations.iter().map(|m| m.version).max();
    if newest.is_some_and(|newest| applied > newest) {
        return Err(RecoveryQaError::UnsupportedSchema(applied));
    }

    for m in migrations {
        let actual = sha256_sql(m.sql);
        if let Some(expected) = m.expected_sha256 {
            if actual != expected {
                return Err(RecoveryQaError::ChecksumMismatch {
                    version: m.version,
                    expected: expected.to_string(),
                    actual,
                });
            }
        }

        let stored: Option<String> = conn
            .query_row(
                "SELECT checksum FROM _qa_migrations WHERE version = ?1;",
                params![m.version],
                |r| r.get(0),
            )
            .optional()?;

        match stored {
            Some(existing) if existing != actual => {
                return Err(RecoveryQaError::ChecksumMismatch {
                    version: m.version,
                    expected: existing,
                    actual,
                });
            }
            Some(_) => continue,
            None => {
                let tx = conn.unchecked_transaction()?;
                if let Err(err) = tx.execute_batch(m.sql) {
                    let _ = tx.rollback();
                    return Err(RecoveryQaError::MigrationFailed {
                        version: m.version,
                        reason: err.to_string(),
                    });
                }
                tx.execute(
                    "INSERT INTO _qa_migrations (version, name, checksum) VALUES (?1, ?2, ?3);",
                    params![m.version, m.name, actual],
                )?;
                tx.commit()?;
            }
        }
    }
    Ok(())
}

/// Writes the backup under a temporary name, so an interrupted run never leaves
/// a file at `backup_path`. An existing backup is never overwritten.
pub fn create_backup_snapshot(
    source_db: &Path,
    key: &str,
    backup_path: &Path,
    simulate_interruption: bool,
) -> Result<String, RecoveryQaError> {
    if backup_path.exists() {
        return Err(RecoveryQaError::BackupExists(backup_path.to_path_buf()));
    }
    let conn = open_sqlcipher(source_db, Some(key), false)?;
    let partial = with_suffix(backup_path, ".partial");
    remove_if_present(&partial)?;

    if simulate_interruption {
        let raw = fs::read(source_db)?;
        fs::write(&partial, &raw[..raw.len() / 2])?;
        return Err(RecoveryQaError::IncompleteBackup);
    }

    let escaped = partial.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))?;
    drop(conn);

    let digest = sha256_bytes(&fs::read(&partial)?);
    fs::write(with_suffix(backup_path, ".sha256"), &digest)?;
    fs::rename(&partial, backup_path)?;
    Ok(digest)
}

/// Verifies a staged copy before it takes the target's place, so a bad backup
/// leaves the existing database untouched.
pub fn restore_backup_snapshot(
    backup_path: &Path,
    expected_sha256: Option<&str>,
    target_db: &Path,
    key: &str,
    allow_replace_existing: bool,
) -> Result<(), RecoveryQaError> {
    if !backup_path.exists() {
        return Err(RecoveryQaError::MissingBackup(backup_path.to_path_buf()));
    }

    let bytes = fs::read(backup_path)?;
    if bytes.len() < 512 {
        return Err(RecoveryQaError::IncompleteBackup);
    }

    // Without a caller-supplied digest the recorded one is required.
    let expected = match expected_sha256 {
        Some(digest) => digest.to_owned(),
        None => fs::read_to_string(with_suffix(backup_path, ".sha256"))
            .map_err(|_| RecoveryQaError::CorruptBackup)?,
    };
    if sha256_bytes(&bytes) != expected.trim() {
        return Err(RecoveryQaError::CorruptBackup);
    }

    if target_db.exists() && !allow_replace_existing {
        return Err(RecoveryQaError::SilentRecreateBlocked);
    }

    let staged = with_suffix(target_db, ".restoring");
    remove_database(&staged)?;
    fs::write(&staged, &bytes)?;
    let verified = open_sqlcipher(&staged, Some(key), false).and_then(|conn| {
        if !integrity_check_ok(&conn)? {
            return Err(RecoveryQaError::CorruptBackup);
        }
        wal_checkpoint_truncate(&conn)
    });
    if let Err(error) = verified {
        remove_database(&staged)?;
        return Err(error);
    }

    // A WAL left by the old database must not be replayed over the restored one.
    remove_if_present(&with_suffix(target_db, "-wal"))?;
    remove_if_present(&with_suffix(target_db, "-shm"))?;
    fs::rename(&staged, target_db)?;
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn remove_if_present(path: &Path) -> Result<(), RecoveryQaError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn remove_database(path: &Path) -> Result<(), RecoveryQaError> {
    remove_if_present(path)?;
    remove_if_present(&with_suffix(path, "-wal"))?;
    remove_if_present(&with_suffix(path, "-shm"))
}

pub fn evaluate_startup(
    db_path: &Path,
    key_provider: &dyn RecoveryKeyProvider,
    migrations: &[MigrationSpec],
    allow_silent_recreate: bool,
) -> StartupOutcome {
    if !db_path.exists() {
        if allow_silent_recreate {
            return StartupOutcome::RecoveryRequired {
                code: "SILENT_RECREATE_BLOCKED",
                detail: "Database missing; silent empty-database recreation is disallowed.".into(),
            };
        }
        return StartupOutcome::RecoveryRequired {
            code: "MISSING_DATABASE",
            detail: "Local database file is missing. Restore from backup or run setup.".into(),
        };
    }

    let key = match key_provider.resolve_key() {
        Ok(k) => k,
        Err(RecoveryQaError::MissingKey) => {
            return StartupOutcome::RecoveryRequired {
                code: "MISSING_KEY",
                detail: "Encryption key is missing.".into(),
            };
        }
        Err(RecoveryQaError::KeyProviderUnavailable) => {
            return StartupOutcome::RecoveryRequired {
                code: "KEY_PROVIDER_UNAVAILABLE",
                detail: "Encryption key store is inaccessible.".into(),
            };
        }
        Err(e) => {
            return StartupOutcome::RecoveryRequired {
                code: "KEY_ERROR",
                detail: e.to_string(),
            };
        }
    };

    let conn = match open_sqlcipher(db_path, Some(&key), false) {
        Ok(c) => c,
        Err(RecoveryQaError::InvalidKeyOrCorrupt) => {
            return StartupOutcome::RecoveryRequired {
                code: "INVALID_KEY_OR_CORRUPT",
                detail: "Unable to decrypt or verify database header.".into(),
            };
        }
        Err(e) => {
            return StartupOutcome::RecoveryRequired {
                code: "DB_OPEN_FAILED",
                detail: e.to_string(),
            };
        }
    };

    match integrity_check_ok(&conn) {
        Ok(true) => {}
        _ => {
            return StartupOutcome::RecoveryRequired {
                code: "CORRUPTED_DATABASE",
                detail: "Database integrity check failed; restore from verified backup.".into(),
            };
        }
    }

    if let Err(e) = run_migrations(&conn, migrations) {
        return StartupOutcome::RecoveryRequired {
            code: "MIGRATION_FAILED",
            detail: e.to_string(),
        };
    }

    StartupOutcome::Ready
}
