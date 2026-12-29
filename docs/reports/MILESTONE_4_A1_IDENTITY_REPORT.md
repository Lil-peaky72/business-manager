# Milestone 4 A1 — implementation report

Branch `feat/milestone-4-a1-identity`, from `main` at `9f46645`. Not merged or deployed.

## Files

- New: `crates/business-manager-identity/`, `crates/business-manager-db/migrations/0002_identity.sql`, `src-tauri/src/identity.rs`, `src-tauri/crates/bm-core/src/actor.rs`, `docs/architecture/IDENTITY.md`, `docs/architecture/AUTHENTICATED_ACTOR.md`.
- Changed: database crate `src/lib.rs` (multi-migration runner), shell `lib.rs`, `database.rs`, `Cargo.toml`/`Cargo.lock`, `bm-core/src/lib.rs`, shell tests, `database-foundation.yml`.
- `0001_foundation.sql` and the encryption settings are unchanged.
- Existing database tests adjusted for schema version 2 (current and "newer" version numbers).
- New dependency: `argon2`.

## Commands and results (Linux)

| Command | Result |
|---|---|
| `cargo test --manifest-path crates/business-manager-db/Cargo.toml --all-targets` | 23 passed |
| `cargo test --manifest-path crates/business-manager-identity/Cargo.toml --all-targets` | 11 passed |
| `cargo test --manifest-path src-tauri/Cargo.toml --workspace` | 13 passed |
| `cargo clippy ... -- -D warnings` on db, identity, shell and bm-core | clean |

Windows results come from GitHub Actions on this branch.

## Limitations

- No owner recovery: a forgotten password cannot be reset. Do not store real data until D-20 is decided.
- Passwords cross Tauri IPC as ordinary strings; copies made by the webview and IPC layer are not wiped.
- Sign-ins, failures and registration are not audited.
- A new installation's migration is transactional, but no backup is taken before upgrading an existing database (database invariant 10).
- "One business per file" is enforced by the service and the bootstrap record, not by a constraint on `business` itself (FIXES.md M-10 awaits approval).
- A Windows administrator can bypass local checks.

## Coordination with A2

- This phase uses migration `0002`. A2 must use `0003`; two branches that both add `0002` cannot both be merged.
- A2 needs `bm_core::actor`. If it starts from `main` before this merges, copy that file byte for byte.
- The `Owner` role already exists after bootstrap.
