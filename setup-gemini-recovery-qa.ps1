# setup-gemini-recovery-qa.ps1
# Creates the complete standalone gemini-recovery-qa/ toolkit in one step.
# Usage (from repository root):
#   powershell -ExecutionPolicy Bypass -File .\setup-gemini-recovery-qa.ps1

$ErrorActionPreference = "Stop"

function Write-QaFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Content
    )
    $dir = Split-Path -Parent $Path
    if ($dir -and -not (Test-Path $dir)) {
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
    }
    Set-Content -Path $Path -Value $Content -Encoding UTF8
    Write-Host "Created $Path"
}

Write-QaFile "gemini-recovery-qa/Cargo.toml" @'
[package]
name = "gemini-recovery-qa"
version = "0.1.0"
edition = "2021"
description = "Standalone SQLCipher database recovery, backup/restore, and startup failure QA toolkit"

[dependencies]
rusqlite = { version = "0.32", features = ["bundled-sqlcipher"] }
sha2 = "0.10"
tempfile = "3.13"
thiserror = "1.0"
'@

Write-QaFile "gemini-recovery-qa/package.json" @'
{
  "name": "gemini-recovery-qa",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {
    "typecheck": "tsc --noEmit",
    "test": "vitest run",
    "test:watch": "vitest",
    "build": "vite build"
  },
  "dependencies": {
    "react": "^18.3.1",
    "react-dom": "^18.3.1"
  },
  "devDependencies": {
    "@testing-library/jest-dom": "^6.6.3",
    "@testing-library/react": "^16.1.0",
    "@testing-library/user-event": "^14.5.2",
    "@types/react": "^18.3.10",
    "@types/react-dom": "^18.3.10",
    "@vitejs/plugin-react": "^4.3.4",
    "jsdom": "^25.0.1",
    "typescript": "^5.7.2",
    "vite": "^6.0.5",
    "vitest": "^2.1.8"
  }
}
'@

Write-QaFile "gemini-recovery-qa/package-lock.json" @'
{
  "name": "gemini-recovery-qa",
  "version": "0.1.0",
  "lockfileVersion": 3,
  "requires": true,
  "packages": {
    "": {
      "name": "gemini-recovery-qa",
      "version": "0.1.0",
      "dependencies": {
        "react": "^18.3.1",
        "react-dom": "^18.3.1"
      },
      "devDependencies": {
        "@testing-library/jest-dom": "^6.6.3",
        "@testing-library/react": "^16.1.0",
        "@testing-library/user-event": "^14.5.2",
        "@types/react": "^18.3.10",
        "@types/react-dom": "^18.3.10",
        "@vitejs/plugin-react": "^4.3.4",
        "jsdom": "^25.0.1",
        "typescript": "^5.7.2",
        "vite": "^6.0.5",
        "vitest": "^2.1.8"
      }
    }
  }
}
'@

Write-QaFile "gemini-recovery-qa/tsconfig.json" @'
{
  "compilerOptions": {
    "target": "ES2022",
    "useDefineForClassFields": true,
    "lib": ["ES2022", "DOM", "DOM.Iterable"],
    "module": "ESNext",
    "skipLibCheck": true,
    "moduleResolution": "bundler",
    "allowImportingTsExtensions": true,
    "isolatedModules": true,
    "moduleDetection": "force",
    "noEmit": true,
    "jsx": "react-jsx",
    "strict": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "noFallthroughCasesInSwitch": true,
    "types": ["vitest/globals", "@testing-library/jest-dom"]
  },
  "include": [
    "frontend/src",
    "frontend/tests",
    "security/src",
    "security/tests",
    "vitest.config.ts"
  ]
}
'@

Write-QaFile "gemini-recovery-qa/vitest.config.ts" @'
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./frontend/tests/setup.ts"],
    include: ["frontend/tests/**/*.test.tsx", "security/tests/**/*.test.ts"]
  }
});
'@

Write-QaFile "gemini-recovery-qa/index.html" @'
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Business Manager — Recovery QA Fixture</title>
  </head>
  <body>
    <div id="root"></div>
  </body>
</html>
'@

Write-QaFile "gemini-recovery-qa/rust/src/lib.rs" @'
use rusqlite::{params, Connection};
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
    #[error("backup file is truncated or incomplete")]
    IncompleteBackup,
    #[error("backup checksum mismatch or corrupted payload")]
    CorruptBackup,
    #[error("silent empty-database recreation is blocked by recovery policy")]
    SilentRecreateBlocked,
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
         PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;"
    ))?;

    let check: Result<i64, rusqlite::Error> =
        conn.query_row("SELECT count(*) FROM sqlite_master;", [], |r| r.get(0));
    match check {
        Ok(_) => Ok(conn),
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
            .ok();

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

pub fn create_backup_snapshot(
    source_db: &Path,
    key: &str,
    backup_path: &Path,
    simulate_interruption: bool,
) -> Result<String, RecoveryQaError> {
    let conn = open_sqlcipher(source_db, Some(key), false)?;
    wal_checkpoint_truncate(&conn)?;

    if simulate_interruption {
        let raw = fs::read(source_db)?;
        let half = raw.len() / 2;
        fs::write(backup_path, &raw[..half])?;
        return Err(RecoveryQaError::IncompleteBackup);
    }

    let escaped_dest = backup_path.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{escaped_dest}';"))?;
    drop(conn);

    let bytes = fs::read(backup_path)?;
    let digest = sha256_bytes(&bytes);
    fs::write(sidecar_path(backup_path), &digest)?;
    Ok(digest)
}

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
    if bytes.len() < 96 {
        return Err(RecoveryQaError::IncompleteBackup);
    }

    let actual_digest = sha256_bytes(&bytes);
    if let Some(expected) = expected_sha256 {
        if actual_digest != expected {
            return Err(RecoveryQaError::CorruptBackup);
        }
    }

    if target_db.exists() && !allow_replace_existing {
        return Err(RecoveryQaError::SilentRecreateBlocked);
    }

    fs::copy(backup_path, target_db)?;
    let restored = open_sqlcipher(target_db, Some(key), false)?;
    if !integrity_check_ok(&restored)? {
        return Err(RecoveryQaError::CorruptBackup);
    }
    Ok(())
}

fn sidecar_path(backup_path: &Path) -> PathBuf {
    let mut os = backup_path.as_os_str().to_os_string();
    os.push(".sha256");
    PathBuf::from(os)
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
'@

Write-QaFile "gemini-recovery-qa/rust/tests/database_recovery.rs" @'
use gemini_recovery_qa::{
    integrity_check_ok, is_plaintext_sqlite_header, open_sqlcipher, run_migrations, sha256_sql,
    wal_checkpoint_truncate, MigrationSpec, RecoveryQaError,
};
use tempfile::TempDir;

const TEST_KEY_GOOD: &str = "qa-synthetic-key-good-001";
const TEST_KEY_BAD: &str = "qa-synthetic-key-bad-999";

fn base_migrations() -> Vec<MigrationSpec> {
    vec![MigrationSpec {
        version: 1,
        name: "create_parties_and_orders",
        sql: "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
              CREATE TABLE invoices (
                id INTEGER PRIMARY KEY,
                customer_id INTEGER NOT NULL REFERENCES customers(id)
              );",
        expected_sha256: None,
    }]
}

#[test]
fn create_reopen_and_reject_wrong_key() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_auth.db");

    let conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();
    run_migrations(&conn, &base_migrations()).unwrap();
    conn.execute("INSERT INTO customers (name) VALUES ('Ilala Traders');", [])
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    assert!(!is_plaintext_sqlite_header(&db).unwrap());

    let reopened = open_sqlcipher(&db, Some(TEST_KEY_GOOD), false).unwrap();
    assert!(integrity_check_ok(&reopened).unwrap());

    let wrong = open_sqlcipher(&db, Some(TEST_KEY_BAD), false);
    assert!(matches!(wrong, Err(RecoveryQaError::InvalidKeyOrCorrupt)));
}

#[test]
fn rollback_and_foreign_key_constraints() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_tx.db");
    let mut conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();
    run_migrations(&conn, &base_migrations()).unwrap();

    assert!(conn
        .execute("INSERT INTO invoices (customer_id) VALUES (404);", [])
        .is_err());

    let tx = conn.transaction().unwrap();
    tx.execute("INSERT INTO customers (name) VALUES ('Rolled Back Co');", [])
        .unwrap();
    tx.rollback().unwrap();

    let count: i64 = conn
        .query_row("SELECT count(*) FROM customers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migration_idempotency_and_checksum_mismatch() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_mig.db");
    let conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();

    let migs = base_migrations();
    run_migrations(&conn, &migs).unwrap();
    run_migrations(&conn, &migs).unwrap();

    let tampered = vec![MigrationSpec {
        version: 1,
        name: "create_parties_and_orders",
        sql: migs[0].sql,
        expected_sha256: Some(Box::leak(sha256_sql("SELECT 1;").into_boxed_str())),
    }];

    let err = run_migrations(&conn, &tampered).unwrap_err();
    assert!(matches!(err, RecoveryQaError::ChecksumMismatch { version: 1, .. }));
}
'@

Write-QaFile "gemini-recovery-qa/rust/tests/backup_restore.rs" @'
use gemini_recovery_qa::{
    create_backup_snapshot, open_sqlcipher, restore_backup_snapshot, run_migrations,
    MigrationSpec, RecoveryKeyProvider, RecoveryQaError, StaticKeyProvider, UnavailableKeyProvider,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY: &str = "qa-synthetic-backup-key-002";

#[test]
fn create_and_restore_backup_snapshot() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let backup = dir.path().join("primary.bak");
    let restored = dir.path().join("restored.db");

    let conn = open_sqlcipher(&src, Some(KEY), true).unwrap();
    run_migrations(
        &conn,
        &[MigrationSpec {
            version: 1,
            name: "init",
            sql: "CREATE TABLE ledger (id INTEGER PRIMARY KEY, amount INTEGER NOT NULL);",
            expected_sha256: None,
        }],
    )
    .unwrap();
    conn.execute("INSERT INTO ledger (amount) VALUES (250000);", [])
        .unwrap();
    drop(conn);

    let digest = create_backup_snapshot(&src, KEY, &backup, false).unwrap();
    restore_backup_snapshot(&backup, Some(&digest), &restored, KEY, false).unwrap();

    let check = open_sqlcipher(&restored, Some(KEY), false).unwrap();
    let sum: i64 = check
        .query_row("SELECT COALESCE(SUM(amount), 0) FROM ledger;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sum, 250000);
}

#[test]
fn rejects_corrupted_incomplete_and_interrupted_backups() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let interrupted = dir.path().join("interrupted.bak");
    let good_bak = dir.path().join("good.bak");
    let target = dir.path().join("target.db");

    let conn = open_sqlcipher(&src, Some(KEY), true).unwrap();
    conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);").unwrap();
    drop(conn);

    let err = create_backup_snapshot(&src, KEY, &interrupted, true).unwrap_err();
    assert!(matches!(err, RecoveryQaError::IncompleteBackup));
    assert!(matches!(
        restore_backup_snapshot(&interrupted, None, &target, KEY, false),
        Err(RecoveryQaError::IncompleteBackup)
    ));

    let digest = create_backup_snapshot(&src, KEY, &good_bak, false).unwrap();
    let mut f = OpenOptions::new().write(true).open(&good_bak).unwrap();
    f.seek(std::io::SeekFrom::Start(64)).unwrap();
    f.write_all(b"BAD_BYTES").unwrap();
    drop(f);

    assert!(matches!(
        restore_backup_snapshot(&good_bak, Some(&digest), &target, KEY, false),
        Err(RecoveryQaError::CorruptBackup)
    ));
}

#[test]
fn prevents_accidental_overwrite_and_detects_key_errors() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let bak = dir.path().join("good.bak");
    let existing_target = dir.path().join("existing.db");

    let c1 = open_sqlcipher(&src, Some(KEY), true).unwrap();
    c1.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);").unwrap();
    drop(c1);

    let c2 = open_sqlcipher(&existing_target, Some(KEY), true).unwrap();
    c2.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);").unwrap();
    drop(c2);

    let digest = create_backup_snapshot(&src, KEY, &bak, false).unwrap();
    let block = restore_backup_snapshot(&bak, Some(&digest), &existing_target, KEY, false);
    assert!(matches!(block, Err(RecoveryQaError::SilentRecreateBlocked)));

    assert!(matches!(
        StaticKeyProvider(None).resolve_key(),
        Err(RecoveryQaError::MissingKey)
    ));
    assert!(matches!(
        UnavailableKeyProvider.resolve_key(),
        Err(RecoveryQaError::KeyProviderUnavailable)
    ));
    let _ = fs::remove_file(bak);
}
'@

Write-QaFile "gemini-recovery-qa/rust/tests/startup_failures.rs" @'
use gemini_recovery_qa::{
    evaluate_startup, open_sqlcipher, MigrationSpec, StartupOutcome, StaticKeyProvider,
    UnavailableKeyProvider,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY: &str = "qa-synthetic-startup-key-003";

#[test]
fn covers_all_startup_failure_and_recovery_states() {
    let dir = TempDir::new().unwrap();
    let missing_db = dir.path().join("missing.db");

    assert_eq!(
        evaluate_startup(&missing_db, &StaticKeyProvider(Some(KEY.into())), &[], false),
        StartupOutcome::RecoveryRequired {
            code: "MISSING_DATABASE",
            detail: "Local database file is missing. Restore from backup or run setup.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(&missing_db, &StaticKeyProvider(Some(KEY.into())), &[], true),
        StartupOutcome::RecoveryRequired {
            code: "SILENT_RECREATE_BLOCKED",
            detail: "Database missing; silent empty-database recreation is disallowed.".into(),
        }
    );

    let db = dir.path().join("app.db");
    let conn = open_sqlcipher(&db, Some(KEY), true).unwrap();
    conn.execute_batch("CREATE TABLE meta (k TEXT PRIMARY KEY);").unwrap();
    drop(conn);

    assert_eq!(
        evaluate_startup(&db, &StaticKeyProvider(None), &[], false),
        StartupOutcome::RecoveryRequired {
            code: "MISSING_KEY",
            detail: "Encryption key is missing.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(&db, &UnavailableKeyProvider, &[], false),
        StartupOutcome::RecoveryRequired {
            code: "KEY_PROVIDER_UNAVAILABLE",
            detail: "Encryption key store is inaccessible.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(&db, &StaticKeyProvider(Some("wrong-key".into())), &[], false),
        StartupOutcome::RecoveryRequired {
            code: "INVALID_KEY_OR_CORRUPT",
            detail: "Unable to decrypt or verify database header.".into(),
        }
    );

    let bad_migration = vec![MigrationSpec {
        version: 99,
        name: "broken_sql",
        sql: "CREATE TABLE INVALID SYNTAX;",
        expected_sha256: None,
    }];
    let mig_outcome = evaluate_startup(&db, &StaticKeyProvider(Some(KEY.into())), &bad_migration, false);
    assert!(matches!(
        mig_outcome,
        StartupOutcome::RecoveryRequired {
            code: "MIGRATION_FAILED",
            ..
        }
    ));

    let len = fs::metadata(&db).unwrap().len();
    let mut f = OpenOptions::new().write(true).open(&db).unwrap();
    f.seek(std::io::SeekFrom::Start(len / 2)).unwrap();
    f.write_all(b"CORRUPT_PAYLOAD").unwrap();
    drop(f);

    let corrupt_outcome = evaluate_startup(&db, &StaticKeyProvider(Some(KEY.into())), &[], false);
    assert!(matches!(
        corrupt_outcome,
        StartupOutcome::RecoveryRequired {
            code: "CORRUPTED_DATABASE",
            ..
        }
    ));
}
'@

Write-QaFile "gemini-recovery-qa/security/src/scanner.ts" @'
export type RecoverySecurityRule =
  | "PLAINTEXT_SQLITE_FILE"
  | "HARDCODED_ENCRYPTION_KEY"
  | "SENSITIVE_LOG_OUTPUT"
  | "UNSAFE_DB_RECREATION"
  | "GENERIC_SQL_COMMAND";

export interface RecoverySecurityFinding {
  rule: RecoverySecurityRule;
  line: number;
  snippet: string;
}

const RULES: Array<{ rule: RecoverySecurityRule; pattern: RegExp }> = [
  { rule: "PLAINTEXT_SQLITE_FILE", pattern: /SQLite format 3|open_plaintext|unencrypted_sqlite/i },
  {
    rule: "HARDCODED_ENCRYPTION_KEY",
    pattern: /(PRAGMA\s+key\s*=\s*['"][^'"]+['"]|const\s+(dbKey|encryptionKey|cipherKey)\s*=\s*['"][^'"]+['"])/i
  },
  { rule: "SENSITIVE_LOG_OUTPUT", pattern: /(console\.(log|warn|error)|tracing::|log::).*(key|passphrase|secret|cipher)/i },
  { rule: "UNSAFE_DB_RECREATION", pattern: /(remove_file.*db.*create|delete_db_on_error|recreate_empty_db)/i },
  { rule: "GENERIC_SQL_COMMAND", pattern: /invoke\s*<\s*[^>]*>\s*\(\s*["'](execute_sql|raw_sql|exec_sql|run_query)["']/i }
];

export function scanRecoverySource(source: string): RecoverySecurityFinding[] {
  const findings: RecoverySecurityFinding[] = [];
  const lines = source.split(/\r?\n/);
  lines.forEach((lineText, index) => {
    for (const { rule, pattern } of RULES) {
      if (pattern.test(lineText)) {
        findings.push({ rule, line: index + 1, snippet: lineText.trim() });
      }
    }
  });
  return findings;
}
'@

Write-QaFile "gemini-recovery-qa/security/tests/security.test.ts" @'
import { scanRecoverySource } from "../src/scanner";

describe("Database Recovery Security Regression Scanner", () => {
  it("detects plaintext SQLite headers, hardcoded keys, sensitive logs, unsafe recreation, and generic SQL IPC", () => {
    const sample = [
      'const header = "SQLite format 3";',
      'const encryptionKey = "literal-demo-key";',
      'console.error("failed to unlock cipher", encryptionKey);',
      "delete_db_on_error();",
      'await invoke<unknown>("raw_sql", { sql: "DELETE FROM ledger" });'
    ].join("\n");

    const findings = scanRecoverySource(sample);
    const rules = findings.map((f) => f.rule);

    expect(rules).toEqual(
      expect.arrayContaining([
        "PLAINTEXT_SQLITE_FILE",
        "HARDCODED_ENCRYPTION_KEY",
        "SENSITIVE_LOG_OUTPUT",
        "UNSAFE_DB_RECREATION",
        "GENERIC_SQL_COMMAND"
      ])
    );
  });

  it("returns zero findings for safe recovery code", () => {
    const safe = [
      'const state = await invoke<{ code: string }>("get_recovery_status");',
      'console.warn("Database recovery required", { code: state.code });'
    ].join("\n");

    expect(scanRecoverySource(safe)).toHaveLength(0);
  });
});
'@

Write-QaFile "gemini-recovery-qa/frontend/src/RecoveryFixture.tsx" @'
import React from "react";

export interface RecoveryFixtureProps {
  code:
    | "MISSING_DATABASE"
    | "MISSING_KEY"
    | "KEY_PROVIDER_UNAVAILABLE"
    | "INVALID_KEY_OR_CORRUPT"
    | "MIGRATION_FAILED"
    | "CORRUPTED_DATABASE"
    | "SILENT_RECREATE_BLOCKED";
  detail: string;
  onRestoreBackup: () => void;
  onRetryStartup: () => void;
}

export const RecoveryFixture: React.FC<RecoveryFixtureProps> = ({
  code,
  detail,
  onRestoreBackup,
  onRetryStartup
}) => {
  return (
    <section role="alert" aria-labelledby="recovery-heading" data-testid="recovery-state">
      <h1 id="recovery-heading">Recovery Required: {code}</h1>
      <p data-testid="recovery-detail">{detail}</p>
      <div>
        <button type="button" onClick={onRestoreBackup}>Restore from Backup</button>
        <button type="button" onClick={onRetryStartup}>Retry Startup</button>
      </div>
    </section>
  );
};
'@

Write-QaFile "gemini-recovery-qa/frontend/tests/setup.ts" @'
import "@testing-library/jest-dom";
'@

Write-QaFile "gemini-recovery-qa/frontend/tests/recovery.test.tsx" @'
import React from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { RecoveryFixture } from "../src/RecoveryFixture";

describe("RecoveryFixture startup failure UI", () => {
  it("renders recovery code, detail, and triggers restore/retry actions via keyboard", async () => {
    const user = userEvent.setup();
    const onRestoreBackup = vi.fn();
    const onRetryStartup = vi.fn();

    render(
      <RecoveryFixture
        code="CORRUPTED_DATABASE"
        detail="Integrity check failed on local database."
        onRestoreBackup={onRestoreBackup}
        onRetryStartup={onRetryStartup}
      />
    );

    expect(screen.getByRole("alert")).toHaveTextContent("CORRUPTED_DATABASE");
    expect(screen.getByTestId("recovery-detail")).toHaveTextContent("Integrity check failed on local database.");

    const restoreBtn = screen.getByRole("button", { name: /restore from backup/i });
    const retryBtn = screen.getByRole("button", { name: /retry startup/i });

    await user.tab();
    expect(restoreBtn).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(onRestoreBackup).toHaveBeenCalledTimes(1);

    await user.tab();
    expect(retryBtn).toHaveFocus();
    await user.keyboard(" ");
    expect(onRetryStartup).toHaveBeenCalledTimes(1);
  });
});
'@

Write-QaFile "gemini-recovery-qa/.github/workflows/qa.yml" @'
name: Database Recovery QA

on:
  pull_request:
  workflow_dispatch:

jobs:
  frontend-and-security:
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: gemini-recovery-qa
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
          cache: "npm"
          cache-dependency-path: gemini-recovery-qa/package-lock.json
      - run: npm ci
      - run: npm run typecheck
      - run: npm test
      - run: npm run build

  rust-recovery-qa:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    defaults:
      run:
        working-directory: gemini-recovery-qa
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt
      - run: cargo fmt --check
      - run: cargo test -- --nocapture
'@

Write-QaFile "gemini-recovery-qa/README.md" @'
# Business Manager — Milestone 3 Database Recovery QA Toolkit

Standalone QA package for testing SQLCipher database reliability, backup/restore integrity, startup failure states, recovery UI fixtures, and static security regressions.

## Commands
- Rust: `cargo fmt --check && cargo test -- --nocapture`
- Frontend & Security: `npm ci && npm run typecheck && npm test && npm run build`
'@

Write-Host "`nCreated gemini-recovery-qa/ package."
