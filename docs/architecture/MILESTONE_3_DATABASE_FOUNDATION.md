# Business Manager — Milestone 3 Database Foundation

**Status:** Implemented on the database workstream branch; validation pending. Not merged or released.
**Scope:** Local encrypted SQLite engine, migration runner, foundational schema, transaction boundary and integrity checks.
**Base:** Milestone 2 owner-accepted commit 4068efb0aa7670fe7984d1968e4041ab4c2bb542.

## 1. Implemented boundary

The Rust crate at crates/business-manager-db owns the local database connection and its safety rules. It is consumed by the Tauri Rust command/domain layer, never by the React webview.

- SQLCipher-backed encrypted SQLite; no plaintext fallback.
- Host-supplied 32-byte random database key; key storage and Windows DPAPI wrapping remain the host key-provider responsibility.
- WAL, synchronous=FULL, foreign keys, secure delete, bounded busy timeout and SQLCipher memory security.
- Runtime check for SQLCipher and SQLite 3.51.3 or newer, matching the WAL-reset safety floor in the accepted architecture.
- Checksummed, forward-only migration 0001; migration SQL is immutable after release.
- Immediate local write transactions; closure errors roll back all writes.
- SQLite integrity and foreign-key checks on open and through an explicit report.
- WAL checkpoint operation for controlled shutdown/backup coordination.
- Foundation records for business, branch, user, role, device, audit, command idempotency and future sync inbox/outbox/cursors/exceptions.

## 2. Initial operating topology

This foundation supports one local database and one local writer per business installation. It does not implement LAN terminals or independent multi-PC replication. D-25 remains open; the current milestone work must be exercised in single-PC mode until the owner decides otherwise.

The schema retains business and branch scope so future modules can enforce tenant/branch ownership. A local database is not a synchronization protocol.

## 3. Atomic command contract

A Rust domain command uses Database::transaction with BEGIN IMMEDIATE. The closure must write every local effect of one business operation together, including its source record, stock/cash effects when those modules exist, audit event, command receipt and outbox event. No network call belongs inside the transaction.

Only after commit may the command report that the action is saved locally. Sync acknowledgement is a separate later state. Retry safety uses a stable command ID and stored request/result receipt; same ID with a different request hash must be rejected by the future command service.

## 4. Schema boundaries

Migration 0001 is deliberately infrastructure-only. Sales, inventory, purchasing, cash, accounting and their posted-record constraints belong to their assigned milestones. This avoids pretending that foundation tables alone implement those workflows.

The schema uses composite business-scoped foreign keys. Audit, inbox and command receipts are append-only/immutable at the database layer. The owner bootstrap sequence is constrained: create a provisioning business, create its initial owner and role membership, then activate the business in the same transaction. Active businesses cannot be created directly without owner provisioning, and the active owner cannot be disabled before ownership is transferred.

## 5. Claude integration contract

Claude's desktop shell should add this crate as a path dependency and manage it in Tauri state behind a Rust mutex. Startup must obtain a key from a dedicated host key-provider interface and call Database::open(path, key). The webview must never receive the key, raw connection, database path or generic SQL capability.

Do not duplicate the migration runner or create a second SQLite connection manager in the Tauri shell. The crate's Database, transaction, read, integrity_check, checkpoint and schema_version methods are the initial typed boundary. Expand this API through explicit domain-oriented methods as later modules arrive.

## 6. Not yet implemented or proven

- Windows DPAPI wrapping, recovery-passphrase wrapping and key rotation.
- Backup creation/restore, restore drills and recovery reconciliation.
- LAN listener, terminal pairing, central synchronization transport and licensing.
- Domain posting services and business screens.
- Automated build/test execution on this branch, Windows runtime validation, power-loss testing, WAL stress tests and security review.

No production readiness or pilot readiness is claimed. The next verification gate is a successful CI build/test on Windows and Linux, followed by integration with Claude's Tauri shell.
