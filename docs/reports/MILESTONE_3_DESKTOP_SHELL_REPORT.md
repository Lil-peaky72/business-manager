# Milestone 3 — Desktop shell implementation report

**Author:** Claude, desktop workstream. **Branch:** `feat/milestone-3-desktop-shell`. Not merged or deployed.
**Database input:** `feat/milestone-3-database-foundation` at `ca5d833`, merged into this branch unchanged.

## What was built

- Tauri 2 application with React and strict TypeScript; NSIS installer configuration with offline WebView2.
- Shell with the seven navigation groups, plus starting, failure and retry states. Modules are placeholders.
- One typed command, `app_startup`. The webview receives no key, path, connection or SQL.
- `bm-core`: startup sequence behind a small `LocalDatabase` port.
- `src-tauri/src/database.rs`: adapter from the port to `business_manager_db::Database`, held behind a mutex.
- `src-tauri/src/key.rs`: host key provider. Random 32-byte key, wrapped with Windows DPAPI (current user), written durably before the database is created. An existing database never gets a new key. No plaintext fallback on any platform.
- `.gitattributes` keeps `*.sql` as LF, because the migration checksum is computed over the file bytes.
- Single-instance plugin, so two processes do not open one database. Strict content security policy.

## Dependencies added

React, `@tauri-apps/api` and Tauri (required stack); Vite, Vitest, Testing Library, jsdom (build and tests); `tauri-plugin-log`, `tauri-plugin-single-instance`; `getrandom` (key generation), `zeroize` (wipe key material), `windows-sys` (DPAPI); `rusqlite` without features (to read error codes); `tempfile` (tests). No paid services.

## Verification (Linux)

- `npm run typecheck`, `npm run build`: pass.
- `npm test`: 6 passed.
- `cargo test --manifest-path src-tauri/Cargo.toml --workspace`: 10 passed.
- `cargo clippy` on the shell crates with `-D warnings`: pass.
- `cargo test --all-targets` on the database crate at `ca5d833`: 6 passed.
- Release build, launched with networking disabled: shows the expected `key_unavailable` failure and creates no files.

Windows results come from the `desktop` GitHub Actions workflow for this branch. DPAPI code cannot be compiled or tested on Linux.

## Findings for the database workstream (crate not modified)

1. Its CI fails at `cargo fmt --check` on both platforms, so tests and Clippy never ran there.
2. Without `*.sql text eol=lf`, a Windows checkout could change the migration checksum. This branch adds the rule.
3. `transaction` accepts only `rusqlite::Error`, so domain services cannot roll back with their own typed errors.
4. A wrong key and a damaged file both surface as a generic SQLite error, as does a failed migration. The shell reports these as `open_failed`; typed variants would give better advice.

## Known limitations

- No recovery key: a lost Windows profile means an unreadable database. Needed before real data is stored.
- No backup, restore or key rotation. A second migration needs a verified backup first.
- If `business.db` is deleted while `database.key` remains, an empty database is created without warning.
- The installer is unsigned and has not been installed by a person on a Windows PC.
- The ready state has not been visually checked in the native window.
- SQLCipher and OpenSSL licence notices still need to ship with the installer.

## Integration checks for the owner of integration

- Confirm the key provider matches the intended key lifecycle.
- Decide whether to fix findings 1, 3 and 4 in the crate.
- Install the CI artifact on a clean, offline Windows 10/11 PC.
