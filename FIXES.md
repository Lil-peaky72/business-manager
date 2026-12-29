# Business Manager — Milestone 3 Database Foundation Fixes

This document accompanies `REVIEW_REPORT.md`, summarizes every concrete fix applied to `crates/business-manager-db/`, explains why each change is necessary, and separates items that require architectural/owner approval.

> **Important checksum notice:** PR #1 (`feat/milestone-3-database-foundation`) has since been squash-merged into `main`. The fixes in this follow-up review are not yet merged; amending the migration here changes its SHA-256 checksum. Amending `crates/business-manager-db/migrations/0001_foundation.sql` changes its SHA-256 checksum. If any persistent database already exists using the prior PR #1 checksum, **do not** amend `0001_foundation.sql`; apply the schema fixes as `0002_*.sql` with owner approval instead.

> **Interface guarantee:** `Database`, `DatabaseError`, `IntegrityReport`, and every public method signature remain **unchanged**.

---

## 1. Applied Fixes (Interface-Preserving)

### 1.1 `crates/business-manager-db/src/lib.rs`

| Finding | Change | Why It Is Necessary |
|---|---|---|
| **C-1** | Add `PRAGMA recursive_triggers = ON;` in `Database::initialize` and verify `== 1` in `verify_runtime_pragmas`. | Prevents `INSERT OR REPLACE` / `REPLACE INTO` from silently deleting and overwriting immutable rows in `audit_log`, `inbox`, and `command_receipt` without firing `BEFORE DELETE` triggers. |
| **H-1** | Move `PRAGMA cipher_memory_security = ON;` **before** `apply_encryption_key`; wrap `hex::encode(key)` in `Zeroizing`; pre-allocate `Zeroizing<String>` pragma buffer with exact capacity; sanitize `execute_batch(&pragma)` errors instead of propagating `rusqlite::Error`; verify `PRAGMA cipher_memory_security == "1"` after the first encrypted read. | `sqlcipher_mem_security_on` defaults to `0` in `sqlcipher-src-421.0.0`. Moving it first ensures SQLite allocations holding the key text are wiped on free. Zeroizing the intermediate hex `String` and sanitizing errors closes heap-residue and error-string key-leakage paths. |
| **H-2** | Add `ensure_supported_schema` and run it **before** `PRAGMA journal_mode = WAL`; reject non-empty databases missing `schema_migrations`; move `schema_migrations` existence/creation, version check, checksum check, `FOUNDATION_SQL`, and migration row insert into a single `BEGIN IMMEDIATE` transaction; add `CHECK (version > 0)` and `CHECK (length(checksum) = 64)` to `schema_migrations`. | Prevents mutating a newer-schema database's journal header to `wal` before rejecting it, avoids creating `schema_migrations` on unmanaged/corrupt DBs, and eliminates the TOCTOU race between version/checksum checks and migration execution. |
| **M-1** | Add RAII `ReadOnlyGuard` inside `Database::read` that saves prior `PRAGMA query_only`, enables `PRAGMA query_only = ON`, and on drop rolls back any dangling uncommitted transaction (`!is_autocommit()`) and restores prior `query_only`. | Prevents accidental writes and leaked open transactions from domain read services while keeping the existing `read(&self, impl FnOnce(&Connection) -> ...)` signature intact. |
| **M-2** | In `Database::open`, check `std::fs::metadata(path)` and reject existing regular files with `len() == 0` with `DatabaseError::IntegrityCheckFailed`. | Prevents SQLite from silently treating a truncated `0`-byte file as a brand-new database and overwriting forensic/recovery evidence. |
| **M-3** | In `Database::checkpoint`, reject `log_frames < 0 \|\| checkpointed < 0` (non-WAL DB) and `log_frames != checkpointed` (incomplete checkpoint). | Previously `checkpoint()` silently returned `Ok(())` on non-WAL databases (`(0, -1, -1)`) and ignored partial checkpoint counts. |
| **M-6** | Replace `unwrap_or(0)` in `ensure_wal_safe_sqlite` with strict `parse_sqlite_version` / `parse_numeric_component` requiring exactly 3 ASCII-digit components (`major.minor.patch`). | Prevents accepting malformed or pre-release strings such as `"3.52"` or `"3.52.0-rc1"`. |
| **M-7** | Set `PRAGMA journal_size_limit = 67108864;` (64 MiB). | Bounds post-checkpoint `-wal` file growth on low-disk Windows installations without limiting active transactions. |
| **M-8** | Enable `DbConfig::SQLITE_DBCONFIG_DEFENSIVE` and disable `SQLITE_DBCONFIG_DQS_DML` and `SQLITE_DBCONFIG_DQS_DDL`. | Prevents accidental corruption of `sqlite_master`/shadow tables and rejects double-quoted string literal bugs. |
| **L-1** | Add `verify_runtime_pragmas` reading back `foreign_keys`, `recursive_triggers`, `synchronous`, `secure_delete`, `temp_store`, and `cipher_memory_security`. | SQLite ignores unknown `PRAGMA` statements silently; explicit read-back catches build/config regressions at startup. |
| **L-6** | Add 16 targeted regression tests in `mod tests` (22 total passing tests). | Locks down every verified defect, cross-tenant FK rejection, `wrong_key` preservation + plaintext rejection, deferred-FK rollback, and busy-reader `CheckpointBusy`. |

### 1.2 `crates/business-manager-db/migrations/0001_foundation.sql`

| Finding | Change | Why It Is Necessary |
|---|---|---|
| **H-3** | Add `app_user_no_delete` (`BEFORE DELETE ON app_user`) and `app_user_immutable_id` (`BEFORE UPDATE OF id, business_id ON app_user`) triggers. | Closes the `DELETE` + `INSERT` bypass of `owner_must_remain_active` enabled by the deferred FK on `business.owner_user_id`, and enforces `DATABASE_DESIGN.md` §2 ("`app_user` ... never deleted or reused"). |
| **H-4** | Change `idx_inbox_stream` to `CREATE UNIQUE INDEX idx_inbox_stream ON inbox (business_id, origin_stream, epoch, seq);`. | Matches `outbox` uniqueness and prevents duplicate/equivocating event sequence numbers from distinct `event_id` values. |
| **M-4** | Add `outbox_immutable_event` (`BEFORE UPDATE OF event_id, business_id, stream_id, epoch, seq, event_type, schema_version, payload_json, payload_hash, signature, created_at ON outbox`). | Protects committed event payload, hash, signature, and stream coordinates while continuing to allow delivery-state updates (`state`, `attempts`, `next_attempt_at`, `last_error`). |
| **M-11** | Replace `idx_user_role_scope` (`ifnull(scope_branch_id, '')`) with two partial unique indexes (`WHERE scope_branch_id IS NULL` and `WHERE scope_branch_id IS NOT NULL`). | Prevents a branch with `id = ''` from colliding with a business-wide role assignment (`scope_branch_id IS NULL`). |

---

## 2. Proposed Changes Requiring Architectural / Owner Approval

These items were **deliberately not changed** in the source files because they alter public APIs, dependency policy, schema semantics, or product policy:

1. **M-2 — Explicit `open_existing` vs `create_new` API**
   - *Proposal:* Stop using `SQLITE_OPEN_CREATE` on normal application startup; expose separate provisioning (`create_new`) and startup (`open_existing`) methods so a missing/moved database file fails loudly instead of silently creating an empty database.
   - *Why approval is needed:* Changes the public `Database` API consumed by PR #2 (`feat/milestone-3-desktop-shell`).
2. **M-1 — Removing raw `&Connection` from `Database::read` (and restricting SQL access in `transaction`)**
   - *Proposal:* Replace `&Connection` with a narrower read interface or attach a SQLite authorizer / separate read-only connection so even buggy/malicious Rust code cannot execute `PRAGMA query_only = OFF`.
   - *Why approval is needed:* Breaking change to `DATABASE_INTERFACE.md` and host callers.
3. **M-5 — `audit_log` `seq` column and hash-chain fork uniqueness**
   - *Proposal:* Add `seq` (per-device monotonic integer) and unique constraints preventing multiple genesis rows (`prev_hash IS NULL`) or duplicate `(business_id, device_id, prev_hash)`.
   - *Why approval is needed:* Changes the audit schema and requires confirming concurrency/ordering rules with the sync/audit contract.
4. **M-4 — `outbox` `DELETE` / retention policy**
   - *Proposal:* Add `BEFORE DELETE ON outbox` (either unconditional or blocking delete when `state <> 'synced'`).
   - *Why approval is needed:* Depends on owner retention/pruning policy (D-22).
5. **M-10 — Enforcing single-business-per-file in SQL**
   - *Proposal:* Add a singleton constraint on `business` if one DB file must never hold more than one row even during provisioning/testing.
   - *Why approval is needed:* Existing unit test inserts a second `business` row to exercise trigger rejection; schema contract should be confirmed.
6. **M-11 — Case/whitespace normalization for `app_user.login`, `branch.code`, `role.name`, `device.number_prefix`**
   - *Proposal:* Add `COLLATE NOCASE` / `lower(trim(...))` unique indexes and non-empty `CHECK` constraints on `id`, `password_hash`, `currency`, `action`, `entity_type`, and `sync_exception` resolution fields (**L-4**).
   - *Why approval is needed:* Defines user-facing identity/uniqueness semantics (including Unicode considerations).
7. **M-9 — Commit workspace `Cargo.lock` and run CI with `--locked`**
   - *Proposal:* Lock `rusqlite`, `libsqlite3-sys`, `sqlcipher-src`, `openssl-src`, and crypto crate versions at the workspace root.
   - *Why approval is needed:* Coordinates with the Cargo workspace structure introduced in PR #2.
8. **M-12 — Pinning SQLCipher parameters & evaluating `PRAGMA cipher_integrity_check`**
   - *Proposal:* Decide explicit format settings (`cipher_page_size`, `cipher_kdf_algorithm`, `cipher_hmac_algorithm`) and upgrade/re-encryption test coverage, plus whether offline integrity checks should invoke `PRAGMA cipher_integrity_check`.
   - *Why approval is needed:* Impacts upgrade lifecycle and backup/startup latency.
9. **H-1 (optional further hardening) — Direct `sqlite3_key` C API instead of `PRAGMA key`**
   - *Proposal:* Add `libsqlite3-sys` as a direct dependency (with version aligned to `rusqlite`) and invoke `sqlite3_key` directly so raw key bytes never enter SQL parsing.
   - *Why approval is needed:* Introduces `unsafe` FFI and an additional direct dependency in `Cargo.toml`.
10. **L-2 / L-3 / L-5 — Zero-key rejection, FK indexes, Windows path/logging/crash testing**
    - *Proposal:* Reject `[0u8; 32]`; add indexes on tenant-scoped FK referencing columns (`DATABASE_DESIGN.md` §11); verify Windows extended-length paths, NTFS ACLs, `cipher_log_level`, AV exclusions, and real power-loss recovery before pilot.
