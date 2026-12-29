# Business Manager — Local Database Interface

**Owner:** ChatGPT, Lead Architect / Database Workstream
**Implementation:** crates/business-manager-db
**Consumer:** Tauri Rust command/domain layer
**Not exposed to:** React webview

## Startup

The host obtains the random 32-byte database key from the platform key provider and opens the encrypted database:

```rust
let database = business_manager_db::Database::open_keeping_copy(database_path, &database_key, copies_folder)?;
```

If this version must change the structure of an existing database, a checked copy of it is written into `copies_folder` first. Without that copy nothing is changed.

The host owns key generation, Windows DPAPI protection, recovery wrapping, account/device lifecycle and key rotation. The database crate does not persist the plaintext key.

## Managed state

Store the database in a mutex-backed Tauri state object. A command must acquire the lock only for the duration of a local operation. Never pass a connection or SQL string to the webview.

## Write transaction

```rust
database.transaction(|tx| {
    // Validate and persist every local effect of one command.
    // Include idempotency receipt, audit and outbox when applicable.
    Ok(())
})?;
```

The transaction uses BEGIN IMMEDIATE. Returning an error rolls back the entire operation. Do not make network calls while the transaction is open. The caller may report local success only after this method returns successfully.

When the computer is connected to a central service, the same transaction also writes one outbox event with the final state of every row it touched. No service has to do this itself, so none can forget it.

## Replication

`replicate(|tx| ...)` applies records that were already accepted elsewhere: from the central service, or this computer's own after a restore. Triggers are off, nothing is queued, and foreign keys are checked at the commit. Only the sync and recovery crates use it, after checking signatures.

## Read and diagnostics

- read(|connection| ...): Rust-only read access.
- integrity_check(): SQLCipher/SQLite/schema version, integrity result and foreign-key violation count.
- schema_version(): applied migration version.
- checkpoint(): WAL truncate checkpoint; a busy result must be surfaced rather than ignored.

## Invariants

1. One SQLite file belongs to one business.
2. Business-scoped tables use composite foreign keys.
3. Money and quantity fields in later domain migrations use integer/exact representations; never binary floating point.
4. A local command commits atomically before any sync attempt.
5. Stable command IDs and immutable command receipts make retries idempotent.
6. Outbox events are committed with their source records; network delivery is outside the transaction.
7. Posted business records are corrected through linked reversal/adjustment events, not edits.
8. Migration files are forward-only and checksummed. Never edit a migration already shipped to customers.
9. Integrity and foreign-key checks must pass before the application opens a migrated database.
10. A failed migration must leave the prior schema recoverable; production migration orchestration must take a verified encrypted backup first.

## Integration limitations

This interface is the initial foundation, not the final domain API. Later milestones add explicit typed repositories/commands for products, inventory, sales, purchases and cash. Do not add generic SQL execution to Tauri commands as a shortcut.
