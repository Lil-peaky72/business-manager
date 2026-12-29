# Business Manager database foundation

This crate owns the local encrypted SQLite connection, schema migration runner, transaction boundary and integrity checks. It is intended to be consumed by the Tauri/Rust command layer; it is never called directly by the React webview.

## Current scope

- One encrypted SQLite database per business installation.
- SQLCipher with a vendored crypto provider; no system SQLite dependency.
- 32-byte random database key supplied by the host application's OS-protected key provider.
- WAL mode, full synchronous durability, foreign keys and bounded busy timeout.
- Checksummed, forward-only, transactional migrations.
- Immediate transactions for write operations.
- Integrity and foreign-key verification.
- Foundation tables for business identity, branch/device/user/role metadata, audit and future sync queues.
- Forward-only migration 0002 for employee records, the permission catalogue and role-integrity constraints; domain services live in the Tauri Rust layer.
- Forward-only migration 0002 for employee records, the permission catalogue and role-integrity constraints; domain services live in the Tauri Rust layer.

This crate does **not** implement the owner sign-in flow, DPAPI key wrapping, business provisioning UI, LAN terminals, synchronization transport, backup UX, or sales/inventory modules. The host must obtain and protect the database key using the approved Windows key lifecycle; never store the plaintext key in app settings, logs, environment files or source control.

## Host integration

Add this crate as a path dependency from the Tauri Rust application. At startup, the host's key provider obtains the 32-byte database key, then calls:

```rust
let db = business_manager_db::Database::open(database_path, &database_key)?;
```

Keep the key provider outside this crate so Windows DPAPI and recovery-passphrase handling remain an explicit platform-security boundary. Keep all database calls inside Rust commands/domain services. Do not expose arbitrary SQL, raw connections or filesystem paths to the webview.

Use `Database::transaction` for a single local business command. Write all related records and the future outbox event in the same transaction. Do not perform network requests inside that closure. A failed closure rolls back the whole operation. A successful local commit is the point at which the UI may report "saved locally"; synchronization is a later concern.

## Schema status

Migration 0001 is the immutable infrastructure baseline. Migration 0002 adds employee/access-control metadata only. Neither migration creates sales, stock, purchasing, cash or accounting tables. Those modules are introduced in their assigned milestones after their domain contracts are implemented.

The current topology is a single local writer. Multi-PC/LAN coordination remains an owner decision; this crate does not make independent database files behave like a shared database.

## Security and release gate

- SQLCipher is required; opening a plaintext SQLite database is not supported.
- The key must be cryptographically random and exactly 32 bytes.
- The build uses rusqlite 0.44 with its bundled SQLCipher source. The bundled SQLite version is newer than the minimum version called out by the architecture's WAL-reset requirement; still run the Windows-targeted build and WAL recovery tests before pilot.
- Do not claim Windows DPAPI integration, backup/restore, key rotation or production readiness until those are implemented and tested.
- Database encryption is not protection against a fully compromised Windows administrator account.
