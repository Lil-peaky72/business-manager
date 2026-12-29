# Business Manager — Milestone 3 independent QA

This is Gemini's independent QA workstream, isolated under `gemini-m3-qa/`. It does not replace production desktop code, the production database crate, or the production React shell.

## Coverage

- SQLCipher adapter checks: encrypted-file header, create/reopen, wrong key, missing key, missing database, migration idempotency/checksum, foreign keys, transaction rollback, integrity checks and WAL checkpoint.
- Startup-state checks: first-run setup, missing database with an existing key, unavailable key, initialization failure and retry.
- React fixture checks: the seven approved navigation groups, loading/error states, retry callback, and offline indicator.
- Heuristic source scanner: representative unsafe patterns around database fallback, key exposure, sensitive logging, raw SQL commands and destructive recreation.

## Run

From this directory (the Cargo manifest explicitly registers both integration-test files under `rust/tests/`):

```sh
cargo fmt --manifest-path Cargo.toml
cargo test --manifest-path Cargo.toml -- --nocapture
npm install --no-audit --no-fund
npm run typecheck
npm test
npm run build
```

## Important limits

The Rust adapter and React shell are independent test fixtures. They are not wired to Tauri production commands or the production database crate. The static scanner is heuristic and cannot establish security. Integration tests against the actual application remain a required follow-up once the production command and database interfaces are stable. No test here proves Windows installer correctness or production readiness.
