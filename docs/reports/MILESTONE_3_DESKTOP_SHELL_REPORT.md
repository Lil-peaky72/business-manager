# Milestone 3 — Desktop shell implementation report

**Status:** Implemented and owner-smoke-tested; PR #2 remains draft, open and unmerged. Not deployed.
**Branch:** `feat/milestone-3-desktop-shell`.
**Current integration base:** main at the database-hardening merge; the desktop branch also contains the PR #4 hardening changes.

## What is implemented

- Tauri 2 desktop application with React and strict TypeScript.
- Seven approved navigation groups with startup, failure and retry states. Business modules remain placeholders; this milestone is the desktop/database foundation, not the business workflows.
- One typed Tauri command, `app_startup`. The webview does not receive the key, database path, connection or SQL capability.
- Rust `bm-core` startup sequence behind a `LocalDatabase` port and a mutex-guarded adapter to `business-manager-db`.
- Random 32-byte database key, protected for the current Windows user with DPAPI. The protected key is durably written before database creation. There is no plaintext fallback.
- Refusal to silently create a replacement database when the protected key exists but the database file is missing; refusal to create a replacement key when the database exists but its key is missing.
- `.gitattributes` preserves LF bytes for SQL migrations so checksums remain stable on Windows.
- Single-instance plugin and restrictive Tauri content security policy.

## Database integration status

The original report described an earlier database input. The current desktop branch includes the subsequent database hardening work.

- Transaction closures support caller-defined error types, with rollback on operation or commit failure.
- Migration checksum mismatch maps to `migration_failed`.
- A schema newer than the application maps to `unsupported_schema`.
- SQLite busy/locked and WAL checkpoint contention map to `locked`.
- DPAPI/key-file failures map to `key_unavailable`.
- A wrong database key and a damaged encrypted database cannot be reliably distinguished by the current SQLCipher/SQLite error surface; both map to the generic `open_failed` code. The UI now gives conservative advice: do not delete or replace either file and contact support.

## Verification evidence

### GitHub Actions

Windows desktop workflow run #11 (`52452424827`) completed successfully on the PR head previously at `9794da97df609cf4e6558926478f5cb78ea646cb`.

Passed steps:
- `npm ci`
- `npm run typecheck`
- `npm test`
- `npm run build`
- Rust workspace tests with `--locked`
- Tauri release build and NSIS bundle creation
- Launch/reopen check: launches the release executable twice, verifies the database and key files remain present, checks startup logs, and confirms the protected key does not change
- Installer artifact upload

This workflow builds the NSIS installer but its launch check runs the release executable directly; it does not itself install the NSIS package.

### Owner-observed Windows smoke test

The owner downloaded and launched the Windows build, confirmed the dashboard and navigation rendered, confirmed the local database reached its ready state, and closed/reopened the application successfully. This is a practical smoke test, not a full security assessment or proof of every module.

## Remaining limitations and release gates

1. **Recovery:** DPAPI protection is scoped to the current Windows user. Loss of the Windows profile can make the database unreadable. A tested recovery mechanism is required before real customer data is stored.
2. **Backup/restore:** No supported backup/restore workflow or restore drill exists. Do not copy a live database file as a backup; WAL must be handled safely.
3. **Key rotation:** Not implemented. Plan it with verified backup and recovery.
4. **Installer validation:** The NSIS bundle is unsigned. CI builds it, but a clean Windows installation/uninstallation test of the actual installer is not evidenced by the workflow.
5. **Third-party notices:** The distributed build uses SQLCipher Community Edition and vendored OpenSSL. Their required copyright/license notices, plus applicable dependency notices, must be included in a user-accessible location and in the distribution before release. SQLCipher's official licensing requirements are documented at https://www.zetetic.net/sqlcipher/license/; OpenSSL 4.x uses Apache License 2.0.
6. **Stress/security validation:** No power-loss/WAL stress test, recovery drill or full independent security assessment is claimed here.

## Scope boundary

This milestone supplies the Windows desktop shell and encrypted local database foundation. Navigation screens are placeholders. Business setup, employee permissions, inventory, sales, purchasing, cash and reporting workflows remain in their later milestones.

No production readiness, pilot readiness or deployment is claimed.
