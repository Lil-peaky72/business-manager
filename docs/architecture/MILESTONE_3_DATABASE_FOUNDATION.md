# Business Manager — Milestone 3 Database Foundation

**Status:** Database engine and hardening are merged into `main`; desktop integration is implemented on `feat/milestone-3-desktop-shell` and PR #2 remains unmerged.
**Scope:** Local encrypted SQLite engine, migration runner, foundational schema, transaction boundary, integrity checks and Windows desktop key integration.
**Base:** Milestone 2 owner-accepted commit 4068efb0aa7670fe7984d1968e4041ab4c2bb542.

## 1. Implemented boundary

The Rust crate at `crates/business-manager-db` owns the local database connection and its safety rules. It is consumed by the Tauri Rust layer, never by the React webview.

- SQLCipher-backed encrypted SQLite; no plaintext fallback.
- Host-generated random 32-byte database key, protected on Windows with current-user DPAPI.
- The protected key is written durably before the database is created. Missing database/key combinations fail closed rather than silently replacing the key or database.
- WAL, synchronous=FULL, foreign keys, secure delete, bounded busy timeout and SQLCipher memory security.
- Runtime check for SQLCipher and SQLite 3.51.3 or newer, matching the WAL-reset safety floor in the accepted architecture.
- Checksummed, forward-only migration 0001; migration SQL is immutable after release and kept LF-normalized by `.gitattributes`.
- Immediate local write transactions; caller-defined closure errors roll back all writes.
- SQLite integrity and foreign-key checks on open and through an explicit report.
- WAL checkpoint operation for controlled shutdown/backup coordination.
- Foundation records for business, branch, user, role, device, audit, command idempotency and future sync inbox/outbox/cursors/exceptions.

## 2. Initial operating topology

This foundation supports one local database and one local writer per business installation. The desktop app enforces a single running instance. It does not implement LAN terminals or independent multi-PC replication. D-25 remains open; the current milestone work must be exercised in single-PC mode until the owner decides otherwise.

The schema retains business and branch scope so future modules can enforce tenant/branch ownership. A local database is not a synchronization protocol.

## 3. Atomic command contract

A Rust domain command uses `Database::transaction` with BEGIN IMMEDIATE. The closure must write every local effect of one business operation together, including its source record, stock/cash effects when those modules exist, audit event, command receipt and outbox event. No network call belongs inside the transaction.

Only after commit may the command report that the action is saved locally. Sync acknowledgement is a separate later state. Retry safety uses a stable command ID and stored request/result receipt; same ID with a different request hash must be rejected by the future command service.

## 4. Schema boundaries

Migration 0001 is deliberately infrastructure-only. Sales, inventory, purchasing, cash, accounting and their posted-record constraints belong to their assigned milestones. This avoids pretending that foundation tables alone implement those workflows.

The schema uses composite business-scoped foreign keys. Audit, inbox and command receipts are append-only/immutable at the database layer. The owner bootstrap sequence is constrained: create a provisioning business, create its initial owner and role membership, then activate the business in the same transaction. Active businesses cannot be created directly without owner provisioning, and the active owner cannot be disabled before ownership is transferred.

## 5. Desktop integration

The Tauri shell manages the database adapter in Rust state behind a mutex. Startup obtains a key from the host key-provider interface and calls `Database::open(path, key)`. The webview receives only the typed startup report; it has no key, raw connection, database path or generic SQL capability.

The database transaction API accepts caller-defined error types, so domain errors can trigger rollback without being flattened into SQLite errors. The adapter maps known engine errors to safe startup codes. A wrong database key and a damaged encrypted file are not reliably distinguishable through the current SQLCipher/SQLite error surface and are reported as generic `open_failed`.

## 6. Not yet implemented or proven

- Recovery-key or recovery-passphrase wrapping; loss of the Windows user profile can make the database unreadable.
- Supported backup/restore workflow, restore drills and recovery reconciliation.
- Key rotation.
- LAN listener, terminal pairing, central synchronization transport and licensing.
- Domain posting services and business screens.
- Power-loss testing, WAL stress tests and full independent security assessment.
- A clean-machine installation test of the actual NSIS installer and code signing.
- The Windows bundle must pass CI verification that the newly configured SQLCipher/OpenSSL licence resources are present; a broader transitive-dependency notice audit remains.

## 7. Verification evidence

The Windows desktop workflow run #11 passed frontend typecheck/tests/build, locked Rust workspace tests, release build, NSIS bundle creation, executable launch/reopen validation and artifact upload. The launch/reopen step exercises the release executable directly; it does not install the NSIS package.

The owner downloaded and launched the Windows build, confirmed the dashboard/navigation and local database ready state, and successfully closed and reopened the application. This is an owner-observed smoke test, not a security assessment or production-readiness claim.

No production readiness or pilot readiness is claimed. Do not store real customer data until recovery and backup/restore protections are implemented and tested.
