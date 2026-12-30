# Business and owner identity (Milestone 4 A1)

## Parts

| Part | Role |
|---|---|
| `crates/business-manager-identity` | All rules: validation, bootstrap, sign-in, lockout, sessions, profile |
| `crates/business-manager-db` | Encrypted storage and migrations (`0002_identity.sql`) |
| `src-tauri/src/identity.rs` | Tauri commands |
| `bm_core::actor` | [Contract for other features](AUTHENTICATED_ACTOR.md) |

## Commands

`business_registered`, `register_business`, `login`, `logout`, `current_session`, `business_profile`, `change_password`, `list_staff_accounts`, `save_staff_account`. Business details are changed with `update_business_details` in the operations service, which records the change in the audit history. Errors are `{ code, detail? }` and carry no input values.

## Bootstrap

One `BEGIN IMMEDIATE` transaction creates the business, the owner, the `Owner` system role and its assignment, activates the business, and writes the single `owner_bootstrap` row. That row cannot be duplicated, changed or deleted. Registration does not sign the owner in.

## Passwords and sign-in

- Argon2id, 19 MiB, 2 iterations, 1 lane, random 16-byte salt, stored as a PHC string.
- 12 characters to 128 bytes. Logins are 3–64 ASCII characters, stored in lower case.
- Unknown login, wrong password and inactive account give the same error.
- After 5 failures: 30 s lock, doubling to at most 15 minutes. It survives restarts.
- No online service is used.

## Staff

- The owner, or someone with `role.assign` for the whole business, gives an employee a username, a temporary password and roles, for all branches or one.
- Nobody but the owner can give, or take over, a role that can do more than they can.
- With a temporary password nothing works except choosing a new one, so nobody else knows it. A new temporary password ends open sessions.
- An inactive employee cannot sign in. Changed permissions count from the next action.
- Passwords are never sent to another computer: a staff member who also works at another branch gets a temporary password there.

## Sessions

One per application process, held in Rust memory. Ends on logout, restart, 15 minutes idle, 12 hours total, or any account change. No token or key reaches the webview.

## Values awaiting owner approval

Password length, lockout steps and both timeouts are proposals.

## Forgotten passwords

Staff get a new temporary password. The owner can reset a forgotten password with the recovery code; see [Backup and recovery](BACKUP_AND_RECOVERY.md).
