# Business Manager — Milestone 3 Database Recovery QA Toolkit

Standalone QA package for testing SQLCipher database reliability, backup/restore integrity, startup failure states, recovery UI fixtures, and static security regressions.

## Commands
- Rust: `cargo fmt --check && cargo test -- --nocapture`
- Frontend & Security: `npm ci && npm run typecheck && npm test && npm run build`
