# Business and owner identity (Milestone 4 A1)

## Parts

| Part | Role |
|---|---|
| `crates/business-manager-identity` | All rules: validation, bootstrap, sign-in, lockout, sessions, profile |
| `crates/business-manager-db` | Encrypted storage and migrations (`0002_identity.sql`) |
| `src-tauri/src/identity.rs` | Tauri commands |
| `bm_core::actor` | [Contract for other features](AUTHENTICATED_ACTOR.md) |

## Commands

`business_registered`, `register_business`, `login`, `logout`, `current_session`, `business_profile`. Business details are changed with `update_business_details` in the operations service, which records the change in the audit history. Errors are `{ code, detail? }` and carry no input values.

## Bootstrap

One `BEGIN IMMEDIATE` transaction creates the business, the owner, the `Owner` system role and its assignment, activates the business, and writes the single `owner_bootstrap` row. That row cannot be duplicated, changed or deleted. Registration does not sign the owner in.

## Passwords and sign-in

- Argon2id, 19 MiB, 2 iterations, 1 lane, random 16-byte salt, stored as a PHC string.
- 12 characters to 128 bytes. Logins are 3–64 ASCII characters, stored in lower case.
- Unknown login, wrong password and inactive account give the same error.
- After 5 failures: 30 s lock, doubling to at most 15 minutes. It survives restarts.
- No online service is used.

## Sessions

One per application process, held in Rust memory. Ends on logout, restart, 15 minutes idle, 12 hours total, or any account change. No token or key reaches the webview.

## Values awaiting owner approval

Password length, lockout steps and both timeouts are proposals.

## Not provided

Employee sign-in and password change while signed in. The owner can reset a forgotten password with the recovery code; see [Backup and recovery](BACKUP_AND_RECOVERY.md).
