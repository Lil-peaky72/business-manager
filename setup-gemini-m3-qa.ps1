# setup-gemini-m3-qa.ps1
# Creates the complete standalone gemini-m3-qa/ package in one step.
# Usage (from repository root):
#   powershell -ExecutionPolicy Bypass -File .\setup-gemini-m3-qa.ps1

$ErrorActionPreference = "Stop"

function Write-ProjectFile {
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

Write-ProjectFile "gemini-m3-qa/Cargo.toml" @'
[package]
name = "gemini-m3-qa"
version = "0.1.0"
edition = "2021"
description = "Standalone Milestone 3 SQLCipher database and desktop startup QA harness"

[dependencies]
rusqlite = { version = "0.32", features = ["bundled-sqlcipher"] }
sha2 = "0.10"
tempfile = "3.13"
thiserror = "1.0"
'@

Write-ProjectFile "gemini-m3-qa/package.json" @'
{
  "name": "gemini-m3-qa",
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

Write-ProjectFile "gemini-m3-qa/tsconfig.json" @'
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
  "include": ["frontend/src", "frontend/tests", "security/src", "security/tests", "vitest.config.ts"]
}
'@

Write-ProjectFile "gemini-m3-qa/vitest.config.ts" @'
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

Write-ProjectFile "gemini-m3-qa/rust/src/lib.rs" @'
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
'@

Write-ProjectFile "gemini-m3-qa/rust/tests/db_reliability.rs" @'
use gemini_m3_qa::{
    file_starts_with_plaintext_sqlite_header, integrity_check_ok, open_sqlcipher, run_migrations,
    sha256_hex, wal_checkpoint_truncate, MigrationSpec, QaDbError,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY_A: &str = "qa-test-key-alpha-987654321";
const KEY_B: &str = "qa-test-key-bravo-123456789";

fn sample_migrations() -> Vec<MigrationSpec> {
    let v1_sql = "CREATE TABLE suppliers (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                  CREATE TABLE purchase_orders (
                    id INTEGER PRIMARY KEY,
                    supplier_id INTEGER NOT NULL REFERENCES suppliers(id)
                  );";
    vec![MigrationSpec {
        version: 1,
        name: "init_suppliers_po",
        sql: v1_sql,
        expected_sha256: None,
    }]
}

#[test]
fn encrypted_db_creation_reopening_and_no_plaintext_header() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_qa.db");

    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    run_migrations(&conn, &sample_migrations(), 1).unwrap();
    conn.execute("INSERT INTO suppliers (name) VALUES ('Mwanza Wholesale');", [])
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    assert!(!file_starts_with_plaintext_sqlite_header(&db_path).unwrap());

    let reopened = open_sqlcipher(&db_path, Some(KEY_A), false).unwrap();
    let count: i64 = reopened
        .query_row("SELECT count(*) FROM suppliers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert!(integrity_check_ok(&reopened).unwrap());
}

#[test]
fn wrong_key_and_missing_key_are_rejected() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_key_test.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);").unwrap();
    drop(conn);

    assert!(matches!(open_sqlcipher(&db_path, None, false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&db_path, Some(""), false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&db_path, Some(KEY_B), false), Err(QaDbError::InvalidKeyOrCorrupt)));
}

#[test]
fn missing_db_is_rejected_when_create_disabled() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("does_not_exist.db");
    assert!(matches!(
        open_sqlcipher(&missing, Some(KEY_A), false),
        Err(QaDbError::MissingDatabase(_))
    ));
}

#[test]
fn transaction_rollback_and_foreign_keys_enforced() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_tx.db");
    let mut conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    run_migrations(&conn, &sample_migrations(), 1).unwrap();

    assert!(conn
        .execute("INSERT INTO purchase_orders (supplier_id) VALUES (9999);", [])
        .is_err());

    let tx = conn.transaction().unwrap();
    tx.execute("INSERT INTO suppliers (name) VALUES ('Temp Supplier');", [])
        .unwrap();
    tx.rollback().unwrap();

    let count: i64 = conn
        .query_row("SELECT count(*) FROM suppliers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migrations_idempotent_checksum_mismatch_and_unsupported_schema() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_mig.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();

    let migs = sample_migrations();
    run_migrations(&conn, &migs, 1).unwrap();
    run_migrations(&conn, &migs, 1).unwrap();

    let bad_hash = sha256_hex("DROP TABLE suppliers;");
    let bad_migs = vec![MigrationSpec {
        version: 1,
        name: "init_suppliers_po",
        sql: migs[0].sql,
        expected_sha256: Some(Box::leak(bad_hash.into_boxed_str())),
    }];
    assert!(matches!(
        run_migrations(&conn, &bad_migs, 1),
        Err(QaDbError::ChecksumMismatch { version: 1, .. })
    ));

    conn.execute(
        "INSERT INTO _qa_schema_migrations (version, name, checksum) VALUES (99, 'future', 'abc');",
        [],
    )
    .unwrap();
    assert!(matches!(
        run_migrations(&conn, &migs, 1),
        Err(QaDbError::UnsupportedSchema { found: 99, supported: 1 })
    ));
}

#[test]
fn corruption_is_detected_on_reopen() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_corrupt.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    conn.execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY, sku TEXT);")
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    let len = fs::metadata(&db_path).unwrap().len();
    let mut f = OpenOptions::new().write(true).open(&db_path).unwrap();
    f.seek(std::io::SeekFrom::Start(len / 2)).unwrap();
    f.write_all(b"CORRUPTED_BLOCK_DATA").unwrap();
    drop(f);

    if let Ok(c) = open_sqlcipher(&db_path, Some(KEY_A), false) {
        assert!(!integrity_check_ok(&c).unwrap_or(false));
    }
}
'@

Write-ProjectFile "gemini-m3-qa/rust/tests/startup_reliability.rs" @'
use gemini_m3_qa::{run_startup_sequence, StartupAdapter, StartupStatus};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct MockStartup {
    key_ok: AtomicBool,
    exists: AtomicBool,
    fail_attempts_left: AtomicUsize,
    silent_recreate: bool,
}

impl StartupAdapter for MockStartup {
    fn key_available(&self) -> bool { self.key_ok.load(Ordering::SeqCst) }
    fn db_exists(&self) -> bool { self.exists.load(Ordering::SeqCst) }
    fn open_and_migrate(&self) -> Result<(), String> {
        let left = self.fail_attempts_left.load(Ordering::SeqCst);
        if left > 0 {
            self.fail_attempts_left.store(left - 1, Ordering::SeqCst);
            Err("transient lock".into())
        } else {
            Ok(())
        }
    }
    fn allow_silent_recreate(&self) -> bool { self.silent_recreate }
}

#[test]
fn startup_flows_and_retry_behavior() {
    let first_run = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(false),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: false,
    };
    assert_eq!(run_startup_sequence(&first_run), StartupStatus::NeedsSetup);

    let key_fail = MockStartup {
        key_ok: AtomicBool::new(false),
        exists: AtomicBool::new(true),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: false,
    };
    assert!(matches!(
        run_startup_sequence(&key_fail),
        StartupStatus::Failed { code: "KEY_PROVIDER_UNAVAILABLE", .. }
    ));

    let retry_flow = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(true),
        fail_attempts_left: AtomicUsize::new(1),
        silent_recreate: false,
    };
    assert!(matches!(
        run_startup_sequence(&retry_flow),
        StartupStatus::Failed { code: "DB_INIT_FAILED", .. }
    ));
    assert_eq!(run_startup_sequence(&retry_flow), StartupStatus::Ready);

    let unsafe_recreate = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(false),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: true,
    };
    assert!(matches!(
        run_startup_sequence(&unsafe_recreate),
        StartupStatus::Failed { code: "UNSAFE_RECREATE_BLOCKED", .. }
    ));
}
'@

Write-ProjectFile "gemini-m3-qa/frontend/src/QaShellFixture.tsx" @'
import React, { useState } from "react";

export const APPROVED_NAV_GROUPS = [
  "Dashboard",
  "Business Administration",
  "Products & Inventory",
  "Sales & Customers",
  "Purchasing & Suppliers",
  "Cash & Expenses",
  "Reports & Audit"
] as const;

export type NavGroup = (typeof APPROVED_NAV_GROUPS)[number];

export interface QaShellFixtureProps {
  status: "loading" | "ready" | "error";
  errorMessage?: string;
  offline?: boolean;
  onRetry?: () => void;
}

export const QaShellFixture: React.FC<QaShellFixtureProps> = ({
  status,
  errorMessage = "Unable to open local database.",
  offline = false,
  onRetry
}) => {
  const [activeGroup, setActiveGroup] = useState<NavGroup>("Dashboard");

  if (status === "loading") {
    return (
      <main role="status" aria-live="polite" data-testid="startup-loading">
        Initializing local workspace...
      </main>
    );
  }

  if (status === "error") {
    return (
      <main role="alert" data-testid="startup-error">
        <p>{errorMessage}</p>
        <button type="button" onClick={onRetry}>
          Retry Startup
        </button>
      </main>
    );
  }

  return (
    <div data-testid="qa-shell">
      <header>
        <span data-testid="connectivity-badge">
          {offline ? "Offline Mode" : "Online"}
        </span>
      </header>
      <nav aria-label="Primary Navigation">
        <ul>
          {APPROVED_NAV_GROUPS.map((group) => (
            <li key={group}>
              <button
                type="button"
                aria-current={activeGroup === group ? "page" : undefined}
                onClick={() => setActiveGroup(group)}
              >
                {group}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <main>
        <h1 data-testid="active-group">{activeGroup}</h1>
      </main>
    </div>
  );
};
'@

Write-ProjectFile "gemini-m3-qa/frontend/tests/setup.ts" @'
import "@testing-library/jest-dom";
'@

Write-ProjectFile "gemini-m3-qa/frontend/tests/shell.test.tsx" @'
import React from "react";
import { render, screen, fireEvent } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { APPROVED_NAV_GROUPS, QaShellFixture } from "../src/QaShellFixture";

describe("Milestone 3 Frontend QA Shell Fixture", () => {
  it("renders all 7 approved navigation groups and switches active view", () => {
    render(<QaShellFixture status="ready" />);
    const buttons = screen.getAllByRole("button");
    expect(buttons).toHaveLength(APPROVED_NAV_GROUPS.length);

    fireEvent.click(screen.getByRole("button", { name: "Purchasing & Suppliers" }));
    expect(screen.getByTestId("active-group")).toHaveTextContent("Purchasing & Suppliers");
    expect(screen.getByRole("button", { name: "Purchasing & Suppliers" })).toHaveAttribute(
      "aria-current",
      "page"
    );
  });

  it("shows loading state with status landmark and live region", () => {
    render(<QaShellFixture status="loading" />);
    const loading = screen.getByRole("status");
    expect(loading).toHaveAttribute("aria-live", "polite");
    expect(loading).toHaveTextContent(/initializing/i);
  });

  it("shows error state with alert landmark and triggers retry callback", async () => {
    const user = userEvent.setup();
    const onRetry = vi.fn();
    render(<QaShellFixture status="error" errorMessage="Key missing" onRetry={onRetry} />);

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Key missing");

    const retryBtn = screen.getByRole("button", { name: /retry startup/i });
    await user.tab();
    expect(retryBtn).toHaveFocus();

    await user.keyboard("{Enter}");
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("displays offline mode indicator", () => {
    render(<QaShellFixture status="ready" offline />);
    expect(screen.getByTestId("connectivity-badge")).toHaveTextContent("Offline Mode");
  });

  describe("ARIA landmarks and keyboard focus", () => {
    it("exposes navigation, banner, and main landmarks in the ready shell", () => {
      render(<QaShellFixture status="ready" />);

      expect(screen.getByRole("banner")).toBeInTheDocument();
      expect(screen.getByRole("navigation", { name: /primary navigation/i })).toBeInTheDocument();
      expect(screen.getByRole("main")).toBeInTheDocument();
      expect(screen.getByRole("heading", { level: 1, name: "Dashboard" })).toBeInTheDocument();
    });

    it("moves focus forward and backward across navigation items with Tab and Shift+Tab", async () => {
      const user = userEvent.setup();
      render(<QaShellFixture status="ready" />);

      const navButtons = APPROVED_NAV_GROUPS.map((group) =>
        screen.getByRole("button", { name: group })
      );

      await user.tab();
      expect(navButtons[0]).toHaveFocus();

      await user.tab();
      expect(navButtons[1]).toHaveFocus();

      await user.tab();
      expect(navButtons[2]).toHaveFocus();

      await user.keyboard("{Shift>}{Tab}{/Shift}");
      expect(navButtons[1]).toHaveFocus();
    });

    it("activates a focused navigation item via Enter and Space keys", async () => {
      const user = userEvent.setup();
      render(<QaShellFixture status="ready" />);

      const cashBtn = screen.getByRole("button", { name: "Cash & Expenses" });
      cashBtn.focus();
      expect(cashBtn).toHaveFocus();

      await user.keyboard("{Enter}");
      expect(screen.getByTestId("active-group")).toHaveTextContent("Cash & Expenses");
      expect(cashBtn).toHaveAttribute("aria-current", "page");

      const reportsBtn = screen.getByRole("button", { name: "Reports & Audit" });
      reportsBtn.focus();
      await user.keyboard(" ");
      expect(screen.getByTestId("active-group")).toHaveTextContent("Reports & Audit");
      expect(reportsBtn).toHaveAttribute("aria-current", "page");
    });

    it("documents roving Arrow key behavior for production nav integration", () => {
      render(<QaShellFixture status="ready" />);

      const first = screen.getByRole("button", { name: APPROVED_NAV_GROUPS[0] });
      const second = screen.getByRole("button", { name: APPROVED_NAV_GROUPS[1] });
      first.focus();

      fireEvent.keyDown(first, { key: "ArrowDown" });
      expect(first).toHaveFocus();
      expect(second).not.toHaveFocus();
    });
  });
});
'@

Write-ProjectFile "gemini-m3-qa/security/src/scanner.ts" @'
export interface SecurityFinding {
  rule:
    | "PLAINTEXT_DB_FALLBACK"
    | "KEY_IN_FRONTEND"
    | "SENSITIVE_LOG"
    | "GENERIC_SQL_IPC"
    | "SILENT_DB_RECREATE";
  line: number;
  snippet: string;
}

const RULES: Array<{ rule: SecurityFinding["rule"]; pattern: RegExp }> = [
  { rule: "PLAINTEXT_DB_FALLBACK", pattern: /fallback.*sqlite|open_unencrypted|plaintext.*db/i },
  { rule: "KEY_IN_FRONTEND", pattern: /PRAGMA\s+key|cipher_key|sqlcipher_key/i },
  { rule: "SENSITIVE_LOG", pattern: /(console\.(log|warn|error)|tracing::|log::).*(passphrase|secret|db_key|encryption_key)/i },
  { rule: "GENERIC_SQL_IPC", pattern: /invoke\s*<\s*[^>]*>\s*\(\s*["'](execute_sql|raw_sql|run_query)["']/i },
  { rule: "SILENT_DB_RECREATE", pattern: /remove_file.*db.*create|delete_and_recreate/i }
];

export function scanSourceContent(source: string): SecurityFinding[] {
  const findings: SecurityFinding[] = [];
  const lines = source.split(/\r?\n/);
  lines.forEach((lineText, idx) => {
    for (const { rule, pattern } of RULES) {
      if (pattern.test(lineText)) {
        findings.push({ rule, line: idx + 1, snippet: lineText.trim() });
      }
    }
  });
  return findings;
}
'@

Write-ProjectFile "gemini-m3-qa/security/tests/security-regressions.test.ts" @'
import { scanSourceContent } from "../src/scanner";

describe("Security static regression checks", () => {
  it("flags disallowed patterns in simulated offending code", () => {
    const badCode = [
      'const db = open_unencrypted("local.db");',
      'invoke<unknown>("raw_sql", { sql: "SELECT 1" });',
      'console.error("failed with encryption_key", key);'
    ].join("\n");

    const findings = scanSourceContent(badCode);
    expect(findings.map((f) => f.rule)).toEqual(
      expect.arrayContaining(["PLAINTEXT_DB_FALLBACK", "GENERIC_SQL_IPC", "SENSITIVE_LOG"])
    );
  });

  it("passes clean frontend and adapter code", () => {
    const cleanCode = [
      'const status = await invoke<{ ready: boolean }>("get_startup_status");',
      'console.info("Startup check completed");'
    ].join("\n");

    expect(scanSourceContent(cleanCode)).toHaveLength(0);
  });
});
'@

Write-ProjectFile "gemini-m3-qa/.github/workflows/qa.yml" @'
name: Milestone 3 QA Package

on:
  pull_request:
  workflow_dispatch:

jobs:
  frontend-and-security:
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: gemini-m3-qa
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
          cache: "npm"
          cache-dependency-path: gemini-m3-qa/package-lock.json
      - run: npm ci
      - run: npm run typecheck
      - run: npm test
      - run: npm run build

  rust-qa:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    defaults:
      run:
        working-directory: gemini-m3-qa
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt
      - run: cargo fmt --check
      - run: cargo test -- --nocapture
'@

Write-ProjectFile "gemini-m3-qa/README.md" @'
# Business Manager — Milestone 3 Independent QA Package

Standalone QA harness for validating SQLCipher reliability, startup recovery, the 7-group React shell fixture, and static security regressions.

## Run Locally
- Rust: `cd gemini-m3-qa && cargo fmt --check && cargo test -- --nocapture`
- Frontend & Security: `cd gemini-m3-qa && npm install && npm run typecheck && npm test && npm run build`

## Integration Points
- `rust/src/lib.rs`: Replace `open_sqlcipher`, `run_migrations`, and `StartupAdapter` with Tauri/SQLCipher production adapters.
- `frontend/src/QaShellFixture.tsx`: Fixture only; wire tests to production shell once IPC contracts stabilize.
'@

Write-Host "`nDone! Run inside gemini-m3-qa/:"
Write-Host "  cargo fmt --check && cargo test -- --nocapture"
Write-Host "  npm install && npm run typecheck && npm test && npm run build"
