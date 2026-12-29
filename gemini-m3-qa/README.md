# Business Manager — Milestone 3 Independent QA Package

Standalone QA harness for validating SQLCipher reliability, startup recovery, the 7-group React shell fixture, and static security regressions.

## Run Locally
- Rust: `cd gemini-m3-qa && cargo fmt --check && cargo test -- --nocapture`
- Frontend & Security: `cd gemini-m3-qa && npm install && npm run typecheck && npm test && npm run build`

## Integration Points
- `rust/src/lib.rs`: Replace `open_sqlcipher`, `run_migrations`, and `StartupAdapter` with Tauri/SQLCipher production adapters.
- `frontend/src/QaShellFixture.tsx`: Fixture only; wire tests to production shell once IPC contracts stabilize.
