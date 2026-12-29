# Business Manager — Milestone 3 Database Foundation Review Report

**Scope:** PR #1 (`feat/milestone-3-database-foundation`) — `crates/business-manager-db/`  
**Files reviewed:**
- `crates/business-manager-db/Cargo.toml`
- `crates/business-manager-db/src/lib.rs`
- `crates/business-manager-db/migrations/0001_foundation.sql`
- `crates/business-manager-db/README.md`
- `.github/workflows/database-foundation.yml`
- `.gitattributes`
- Reference contracts: `docs/architecture/DATABASE_DESIGN.md`, `docs/architecture/DATABASE_INTERFACE.md`, `docs/architecture/MILESTONE_3_DATABASE_FOUNDATION.md`, `docs/architecture/SECURITY_ARCHITECTURE.md`, `docs/architecture/ARCHITECTURE_DECISIONS.md`

**Runtime verified on Linux (this review):**
- Toolchain: `rustc 1.100.0`, `cargo 1.100.0`
- Resolved engine versions: `sqlite_version = 3.54.1` (newer than the `3.51.3` WAL-reset floor), `cipher_version = 4.21.0 community`, `sqlcipher-src v421.0.0+sqlcipher-4.21.0-sqlite-3.54.1-libtomcrypt-1.18.2`, `openssl-src v400.1.0+4.1.0`, `rusqlite 0.44.0`, `libsqlite3-sys 0.41.0`
- Baseline unmodified PR #1: 6/6 existing unit tests passed; 8 defects reproduced directly via test harness (`repro_audit.rs`, removed after verification).
- After surgical fixes: `cargo fmt`, `cargo test --all-targets` (**22/22 passed**), and `cargo clippy --all-targets -- -D warnings` passed on Linux.
- **Not tested in this review:** Windows runtime behavior, NTFS ACLs, AV/backup file-locking, real power-cut/crash recovery, and long-running WAL stress tests. (PR #1 GitHub Actions reports passing checks on both `ubuntu-latest` and `windows-latest` for the *unmodified* branch.)

---

## Executive Summary

Passing CI on PR #1 did not catch several serious integrity, security, and durability flaws because the original 6 unit tests did not exercise immutability triggers, `INSERT OR REPLACE`, owner deletion/replacement, `inbox`/`outbox` invariants, schema-version rejection on rollback-mode files, `0`-byte truncated files, `Database::read()` mutation attempts, or `Database::checkpoint()` edge cases.

All concrete, interface-preserving defects have been reproduced, fixed in-place (with checksum implications for unmerged `0001_foundation.sql` documented in `FIXES.md`), and locked down with regression tests.

| Severity | Count | Verified Defects | Recommendations / Approval Items |
|---|---:|---:|---:|
| Critical | 1 | 1 | 0 |
| High | 4 | 4 | 0 |
| Medium | 12 | 6 | 6 |
| Low | 7 | 0 | 7 |

---

## Critical Findings

### C-1 — `PRAGMA recursive_triggers` defaults to `OFF`, allowing `INSERT OR REPLACE` to bypass immutability triggers
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::initialize` (lines 90–97); affects triggers `audit_log_no_delete`, `inbox_no_delete`, `command_receipt_no_delete` in `crates/business-manager-db/migrations/0001_foundation.sql`
- **Impact:** SQLite leaves `recursive_triggers = OFF` by default. Under `OFF`, conflict resolution for `INSERT OR REPLACE` / `REPLACE INTO` deletes existing conflicting rows *without firing `BEFORE DELETE` triggers*. Any write path using `INSERT OR REPLACE` silently overwrites/deletes supposedly append-only `audit_log`, `inbox`, and `command_receipt` rows, defeating tamper-evidence and idempotency guarantees.
- **Reproduction:** On unmodified PR #1, `PRAGMA recursive_triggers` returned `0`. Inserting row `('a1', ..., 'original', ...)` into `audit_log` and then executing `INSERT OR REPLACE INTO audit_log ... VALUES ('a1', ..., 'tampered', ...)` succeeded and changed `action` from `'original'` to `'tampered'`.
- **Recommended correction:** Execute `PRAGMA recursive_triggers = ON;` in `Database::initialize` and read it back (`== 1`) during startup verification. None of the schema triggers recurse on their own table.
- **Regression test:** `tests::rejects_insert_or_replace_on_immutable_tables`, `tests::runtime_security_pragmas_are_enabled`.

---

## High Findings

### H-1 — Plaintext hex-encoded database key is copied into unzeroized heap memory, used before `cipher_memory_security` is enabled, and can leak via `rusqlite::Error`
- **Status:** Verified defect via direct source inspection of `crates/business-manager-db/src/lib.rs` and `sqlcipher-src-421.0.0/sqlcipher/sqlcipher.c:111112,114262-114279` (**fixed**; direct C-API `sqlite3_key` noted as optional future hardening)
- **Location:** `crates/business-manager-db/src/lib.rs`, `apply_encryption_key` (lines 274–280) and `Database::initialize` (lines 86–97)
- **Impact:** Three compounding key-hygiene flaws:
  1. `hex::encode(key)` allocates an intermediate `String` that is **not** wrapped in `Zeroizing`, so the plaintext 64-char hex key is freed without wiping.
  2. `PRAGMA cipher_memory_security = ON;` executes *after* `apply_encryption_key(&connection, key)?`. In `sqlcipher.c:111112`, `static volatile int sqlcipher_mem_security_on = 0;` defaults to **OFF**, so SQLite's parser/allocator buffers holding the `PRAGMA key` text are freed unzeroized.
  3. `connection.execute_batch(&pragma)?` propagates raw `rusqlite::Error` via `#[from]`; error variants such as `SqlInputError` include the SQL string (`pragma`), which contains the plaintext hex key.
- **Reproduction:** Code inspection of `src/lib.rs:86,96,277-278` and `sqlcipher.c:111112`.
- **Recommended correction:** Execute `PRAGMA cipher_memory_security = ON;` before `apply_encryption_key`, wrap `hex::encode(key)` in `Zeroizing`, pre-allocate the `Zeroizing<String>` pragma buffer to exact capacity (avoiding reallocation copies), sanitize any error from `execute_batch(&pragma)` without wrapping `rusqlite::Error`, and read back `PRAGMA cipher_memory_security` after the first encrypted read (`SELECT count(*) FROM sqlite_master`). (Optional future improvement requiring dependency approval: call `libsqlite3_sys::sqlite3_key` directly to avoid passing key bytes through SQL text parsing.)
- **Regression test:** `tests::runtime_security_pragmas_are_enabled`.

### H-2 — Non-atomic migration setup and `journal_mode = WAL` mutation before schema version verification
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::initialize` (lines 103–114) and `Database::apply_migrations` (lines 158–208)
- **Impact:**
  1. `PRAGMA journal_mode = WAL` executes *before* checking `schema_migrations`. Opening a newer-schema (v2) database stored in rollback (`delete`) mode rewrites its file header to `wal` before returning `NewerSchemaVersion`.
  2. `CREATE TABLE IF NOT EXISTS schema_migrations` runs in autocommit *before* `BEGIN IMMEDIATE`. Opening an unmanaged non-empty database or failing during setup mutates the file by creating an empty `schema_migrations` table.
  3. `MAX(version)` and recorded checksum checks occur *outside* the `IMMEDIATE` transaction, leaving a TOCTOU race if two processes open the file concurrently.
- **Reproduction:** On unmodified PR #1, opening an encrypted v2 DB in `delete` journal mode failed as expected, yet reopened `PRAGMA journal_mode` reported `wal`.
- **Recommended correction:** Check schema compatibility (`ensure_supported_schema`) *before* executing `PRAGMA journal_mode = WAL`, refuse non-empty databases missing `schema_migrations`, and execute `schema_migrations` creation, version check, checksum check, `FOUNDATION_SQL`, and migration row insertion inside **one** `BEGIN IMMEDIATE` transaction.
- **Regression tests:** `tests::rejects_newer_schema_without_mutating_journal_mode`, `tests::rejects_unmanaged_non_empty_database_without_creating_schema_migrations`, `tests::rejects_migration_checksum_mismatch`.

### H-3 — `DELETE` + `INSERT` bypasses `owner_must_remain_active` via deferred composite FK on `business.owner_user_id`
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed** in unreleased `0001_foundation.sql`)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`, `app_user` (lines 21–34), `business` FK (lines 16–18), and `owner_must_remain_active` (lines 285–298)
- **Impact:** `owner_must_remain_active` is `BEFORE UPDATE OF status ON app_user`. When no `ON DELETE RESTRICT` child row references the owner yet (e.g., immediately after owner bootstrap), `DELETE FROM app_user` followed by `INSERT INTO app_user (..., status = 'disabled')` with the same `(business_id, id)` inside one transaction bypasses `owner_must_remain_active` completely; the `DEFERRABLE INITIALLY DEFERRED` FK on `business(id, owner_user_id)` passes at `COMMIT`. This also violates `DATABASE_DESIGN.md` §2 ("`app_user` ... never deleted or reused"). Note: once `audit_log` or another `ON DELETE RESTRICT` table references the user, that FK blocks deletion, which masked the defect in later sequences.
- **Reproduction:** On unmodified PR #1, immediately after bootstrapping active business `b1` with owner `u1`, deleting and re-inserting `u1` with `status = 'disabled'` in one transaction committed and left the active business with a disabled owner.
- **Recommended correction:** Add `BEFORE DELETE ON app_user` and `BEFORE UPDATE OF id, business_id ON app_user` triggers raising `ABORT`.
- **Regression test:** `tests::rejects_delete_and_identity_change_on_app_user`.

### H-4 — Missing `UNIQUE (business_id, origin_stream, epoch, seq)` on `inbox` allows duplicate/equivocating event sequence numbers
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed** in unreleased `0001_foundation.sql`)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`, `inbox` (lines 158–167) and `idx_inbox_stream` (lines 222–223)
- **Impact:** `outbox` enforces `UNIQUE (business_id, stream_id, epoch, seq)`, but `inbox` only has a non-unique index `idx_inbox_stream`. Two distinct `event_id` values claiming the exact same `(business_id, origin_stream, epoch, seq)` can both be inserted into `inbox`, compromising stream-sequence integrity and replay protection.
- **Reproduction:** On unmodified PR #1, inserting `('e1', 'b1', 's1', 1, 1, ...)` and `('e2', 'b1', 's1', 1, 1, ...)` into `inbox` both succeeded.
- **Recommended correction:** Change `idx_inbox_stream` to `CREATE UNIQUE INDEX idx_inbox_stream ON inbox (business_id, origin_stream, epoch, seq);`. (Note: sync ingestion should catch uniqueness violations and record them in `sync_exception` rather than overwriting `inbox`.)
- **Regression test:** `tests::rejects_duplicate_inbox_stream_sequence`.

---

## Medium Findings

### M-1 — `Database::read` exposes raw `&Connection` with no read-only guard
- **Status:** Verified defect (reproduced on unmodified PR #1; **mitigated** while preserving public signature; full isolation needs architectural approval)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::read` (lines 150–155)
- **Impact:** Domain read closures can accidentally execute `INSERT`/`UPDATE`/`DELETE`/`DROP`, alter `PRAGMA` settings, or leave an open `BEGIN` transaction on the shared connection (breaking subsequent `transaction()` calls).
- **Reproduction:** On unmodified PR #1, `database.read(|c| c.execute("INSERT INTO app_meta ...", ...))` succeeded.
- **Recommended correction:** Wrap `read()` in an RAII guard that enables `PRAGMA query_only = ON`, restores the previous `query_only` state on drop, and rolls back any uncommitted dangling transaction (`!is_autocommit()`). **Architectural note:** A closure with `&Connection` could still intentionally run `PRAGMA query_only = OFF`; true enforcement requires replacing `&Connection` with a restricted wrapper or separate read-only handle (requires approval).
- **Regression test:** `tests::read_enforces_query_only_and_cleans_up_dangling_transaction`.

### M-2 — `Database::open` silently initializes over missing paths and `0`-byte truncated files
- **Status:** Verified defect for `0`-byte files (reproduced on unmodified PR #1; **fixed** for `0`-byte files; split `open_existing`/`create_new` API needs architectural approval)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::open` (lines 68–72)
- **Impact:** `Connection::open` uses `SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE`. If a database file is truncated to `0` bytes by a power cut, partial copy, or disk error, SQLite treats it as a fresh database and silently overwrites it with an empty schema. Similarly, a mistyped/missing path silently creates a new empty DB instead of alerting the user.
- **Reproduction:** On unmodified PR #1, creating an empty `0`-byte file and calling `Database::open` silently initialized a new schema inside it.
- **Recommended correction:** Refuse existing regular files with `len() == 0` in `Database::open`. **Architectural approval item:** Split `open` into explicit `create_new` (provisioning) and `open_existing` (normal startup without `SQLITE_OPEN_CREATE`) so missing existing databases are never silently recreated.
- **Regression test:** `tests::rejects_empty_zero_byte_database_file`.

### M-3 — `Database::checkpoint()` ignores `log_frames` and `checkpointed` counts
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::checkpoint` (lines 246–256)
- **Impact:** On non-WAL databases (including `open_in_memory`), `PRAGMA wal_checkpoint(TRUNCATE)` returns `(0, -1, -1)`. Checking only `busy != 0` silently returns `Ok(())`. It also does not verify `log_frames == checkpointed`, so a partial checkpoint would not be surfaced.
- **Reproduction:** On unmodified PR #1, `db.checkpoint()` returned `Ok(())` on an in-memory (non-WAL) database.
- **Recommended correction:** Reject `log_frames < 0 || checkpointed < 0` and `log_frames != checkpointed` with `DatabaseError::IntegrityCheckFailed`.
- **Regression test:** `tests::checkpoint_rejects_non_wal_and_handles_wal_and_busy_reader`.

### M-4 — `outbox` allows mutating committed event payloads, hashes, signatures, and sequence identifiers
- **Status:** Verified defect (reproduced on unmodified PR #1; **fixed** in unreleased `0001_foundation.sql`; `DELETE` policy needs architectural approval)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`, `outbox` (lines 137–156)
- **Impact:** Only `state`, `attempts`, `next_attempt_at`, and `last_error` should change after an outbox event is committed. Without a trigger, `payload_json`, `payload_hash`, `signature`, `seq`, etc. can be altered in place, breaking auditability and signed-event integrity.
- **Reproduction:** On unmodified PR #1, `UPDATE outbox SET payload_json = '{"a":999}'` succeeded without error.
- **Recommended correction:** Add `BEFORE UPDATE OF event_id, business_id, stream_id, epoch, seq, event_type, schema_version, payload_json, payload_hash, signature, created_at ON outbox` raising `ABORT`. **Architectural approval item:** Decide `DELETE` retention policy for `synced` vs unsynced `outbox` rows before adding a `BEFORE DELETE` trigger.
- **Regression test:** `tests::protects_outbox_payload_while_allowing_delivery_state_updates`.

### M-5 — `audit_log` hash-chain has no `seq` column or fork-prevention uniqueness constraints
- **Status:** Gap vs `DATABASE_DESIGN.md` §8 (**needs architectural approval**; not modified)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`, `audit_log` (lines 112–135)
- **Impact:** `DATABASE_DESIGN.md` §8 calls for `seq` and per-device hash chaining. Without `seq` or unique constraints on `(business_id, device_id, prev_hash)` (and a partial unique index for `prev_hash IS NULL`), multiple genesis entries or forked chains can be appended for the same device.
- **Recommended correction:** Confirm per-device `seq` numbering and chain-head uniqueness rules before adding columns/unique indexes.

### M-6 — `ensure_wal_safe_sqlite` silently coerces unparseable version parts to `0`
- **Status:** Verified defect by code inspection (**fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `ensure_wal_safe_sqlite` (lines 291–306)
- **Impact:** Using `part.parse::<u32>().unwrap_or(0)` accepts non-standard or pre-release version strings like `"3.52"`, `"3.52.0-rc1"`, or `"3.52.x"` as `(3, 52, 0) >= (3, 51, 3)`.
- **Recommended correction:** Parse strictly as 3 non-empty ASCII-digit components (`major.minor.patch`); reject anything else with `DatabaseError::SqliteVersionTooOld`.
- **Regression test:** `tests::sqlite_version_parser_is_strict`.

### M-7 — `PRAGMA journal_size_limit` is unset
- **Status:** Recommendation (**fixed** defensively at 64 MiB)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::initialize`
- **Impact:** After bursts or lingering readers, the `-wal` file may remain unnecessarily large on low-disk Windows machines. Setting `PRAGMA journal_size_limit = 67108864;` caps post-checkpoint WAL file size without constraining active transactions.

### M-8 — SQLite defensive flags (`SQLITE_DBCONFIG_DEFENSIVE`, `DQS_DML`, `DQS_DDL`) are not enabled
- **Status:** Recommendation (**fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::initialize`
- **Impact:** Enabling `SQLITE_DBCONFIG_DEFENSIVE` blocks accidental corruption of `sqlite_master` / writable schema / shadow tables; disabling `SQLITE_DBCONFIG_DQS_DML` and `SQLITE_DBCONFIG_DQS_DDL` rejects double-quoted string literal bugs.

### M-9 — No `Cargo.lock` committed and floating SemVer range in `Cargo.toml`
- **Status:** Recommendation (CI/workspace decision; not modified)
- **Location:** `crates/business-manager-db/Cargo.toml` (line 11), `.github/workflows/database-foundation.yml`
- **Impact:** `rusqlite = "0.44.0"` resolved dynamically to `sqlcipher-src 4.21.0` / `sqlite 3.54.1` / `openssl-src 4.1.0` at review time. Without a committed workspace `Cargo.lock` and `--locked` in CI, builds are not reproducible across Windows/Ubuntu or future commits.

### M-10 — Single-business-per-file invariant is not enforced in SQL
- **Status:** Architectural approval item (not modified)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`, `business` (lines 5–19)
- **Impact:** `DATABASE_INTERFACE.md` invariant #1 specifies one SQLite file per business, yet the schema accepts multiple `business` rows (and the existing test `owner_bootstrap_is_atomic_and_active_business_requires_owner` attempts inserting `'business-2'` as `'active'`).
- **Recommended correction:** Confirm whether single-business enforcement belongs in SQL (singleton key) or in the Rust domain layer; do not silently change semantics while tests rely on multiple provisioning rows.

### M-11 — `idx_user_role_scope` collides on `scope_branch_id = ''` vs `NULL`; case-sensitive `login`/`code`/`number_prefix`
- **Status:** Verified edge-case defect for `idx_user_role_scope` (**fixed** in unreleased `0001_foundation.sql`); case folding is an owner decision
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql` (lines 84–85; `app_user.login` line 32; `branch.code` line 45; `device.number_prefix` line 101)
- **Impact:** `ifnull(scope_branch_id, '')` conflates a branch whose `id` is `''` with a business-wide role (`NULL`). Separately, `UNIQUE (business_id, login)` allows `'owner'` and `'Owner'` (and `' owner '`) to coexist in the same business.
- **Recommended correction:** Replaced `idx_user_role_scope` with two partial unique indexes (`WHERE scope_branch_id IS NULL` and `WHERE scope_branch_id IS NOT NULL`). Confirm case/Unicode normalization policy for `login`, `code`, `name`, and `number_prefix` before altering uniqueness constraints.
- **Regression test:** `tests::user_role_partial_unique_indexes_distinguish_null_and_empty_branch_scope`.

### M-12 — SQLCipher format parameters are unpinned and `PRAGMA cipher_integrity_check` is not invoked
- **Status:** Recommendation / upgrade-safety item (not modified)
- **Location:** `crates/business-manager-db/src/lib.rs`, `apply_encryption_key` / `integrity_check`
- **Impact:** Raw `x'...'` keys bypass PBKDF2 (`kdf_iter`), but `cipher_page_size`, `cipher_kdf_algorithm`, and `cipher_hmac_algorithm` still rely on SQLCipher defaults. A future major SQLCipher upgrade changing defaults would break opening existing databases without an explicit migration path. Additionally, `PRAGMA integrity_check` does not verify HMACs of unreferenced freelist pages the way `PRAGMA cipher_integrity_check` does.
- **Recommended correction:** Document pinned SQLCipher 4 format settings (or verify compatibility tests across upgrades) and evaluate adding `PRAGMA cipher_integrity_check` in offline backup/maintenance diagnostics (requires checking performance and in-memory behavior).

---

## Low Findings & Untested Hypotheses

### L-1 — Startup PRAGMAs were not read back to confirm they took effect
- **Status:** Recommendation (**fixed**)
- **Location:** `crates/business-manager-db/src/lib.rs`, `Database::initialize`
- **Detail:** SQLite silently ignores unrecognized `PRAGMA` names. Read-back verification (`verify_runtime_pragmas`) now confirms `foreign_keys = 1`, `recursive_triggers = 1`, `synchronous = 2`, `secure_delete = 1`, `temp_store = 2`, and `cipher_memory_security = 1`.

### L-2 — `validate_key` accepts an all-zero 32-byte key (`[0u8; 32]`)
- **Status:** Recommendation (not modified)
- **Location:** `crates/business-manager-db/src/lib.rs`, `validate_key` (lines 267–272)
- **Detail:** Rejecting an all-zero buffer catches uninitialized-buffer bugs without meaningfully shrinking keyspace, though coordinate with host key-provider tests first.

### L-3 — Missing indexes on tenant-scoped foreign-key referencing columns
- **Status:** Recommendation (not modified)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`
- **Detail:** `DATABASE_DESIGN.md` §11 specifies indexing referencing FK columns. Missing indexes include: `user_role (business_id, role_id)`, `user_role (business_id, scope_branch_id)`, `audit_log (business_id, branch_id)`, `audit_log (business_id, device_id)`, `command_receipt (business_id, device_id)`, `command_receipt (business_id, user_id)`, and `sync_exception (business_id, resolved_by)`.

### L-4 — Minor schema CHECK and convention gaps
- **Status:** Recommendation (not modified)
- **Location:** `crates/business-manager-db/migrations/0001_foundation.sql`
- **Detail:**
  - `business.currency` checks `length(currency) = 3` (accepts `'   '` or `'tzs'`).
  - `app_user.password_hash` allows empty string `''`.
  - `id` columns lack `CHECK (length(trim(id)) > 0)`.
  - `sync_exception` allows `state = 'resolved'` with `resolved_by IS NULL` or `resolved_at IS NULL`.
  - `sync_cursor.last_position` does not prevent backward regression.
  - `audit_log.action` and `entity_type` allow empty/whitespace strings.
  - `user_role` uses `PRIMARY KEY (id)` instead of `PRIMARY KEY (business_id, id)`.
  - `schema_migrations` lacked `CHECK (version > 0)` and `CHECK (length(checksum) = 64)` (**fixed** in `src/lib.rs` table creation).

### L-5 — Windows-specific reliability observations (untested on Windows in this review)
- **Status:** Untested hypotheses / operational recommendations
- **Details:**
  - **File paths:** `rusqlite 0.44.0` (`src/lib.rs:309-320`, `path_to_cstring`) uses `Path::to_str()` on non-Unix platforms, returning `Error::InvalidPath` for non-UTF-16-valid paths. Long paths (> 260 chars) may also need extended-length path handling (`\\?\`).
  - **Antivirus / Windows Search / backup locking:** Mandatory Windows file locks on `.db`, `-wal`, or `-shm` can trigger `SQLITE_BUSY` / `CheckpointBusy` beyond the 5-second `BUSY_TIMEOUT`.
  - **Power-loss durability:** `synchronous = FULL` is correct for power cuts; real Windows crash/power-loss testing remains required before pilot.
  - **NTFS ACLs:** New `.db`/`-wal`/`-shm` files inherit parent directory ACLs; the Tauri host must enforce restrictive permissions on the hub data directory.
  - **SQLCipher stderr logging:** Wrong-key attempts emit `ERROR CORE sqlcipher_page_cipher: hmac check failed for pgno=1` directly to stderr (verified on Linux). No key material is leaked, though configuring `cipher_log_level` may reduce noise in desktop logs.
  - **SQL line endings:** `.gitattributes` sets `*.sql text eol=lf`, mitigating Windows CRLF checksum drift in git checkouts.

### L-6 — Original test suite blind spots
- **Status:** Verified (**fixed** with 16 new regression tests, 22 total)
- **Detail:** `wrong_key_cannot_open_existing_database` did not verify the original DB remained readable or test plaintext SQLite rejection. `tenant_tables_require_business_scope` only checked `PRAGMA foreign_keys == 1` without attempting cross-tenant inserts.

### L-7 — `Database::transaction` / `Database::read` SQL escape hatch on `&Transaction` / `&Connection`
- **Status:** Theoretical caveat (interface-preserving note)
- **Detail:** Because `rusqlite::Transaction` derefs to `Connection`, trusted Rust callers inside `transaction()` could theoretically execute SQL `COMMIT`/`ROLLBACK` directly; callers inside `read()` could execute `PRAGMA query_only = OFF`. Keep all callers strictly inside Rust domain services and never expose dynamic SQL.
