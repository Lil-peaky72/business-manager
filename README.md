# Business Manager

Offline-first business management software for independent businesses.

## Skills and project guidance

Project agent skills live in `.agents/skills/`. Read the relevant skill before making substantial UI, frontend, or business-domain changes.

- `frontend-design`: distinctive visual design direction.
- `react-best-practices`: React/Next.js performance guidance.
- `business-manager-ui-quality`: accessibility and operational UI QA.
- `business-management-workflows`: business rules and offline-first operations.

See [Upstream skills and licences](docs/UPSTREAM_SKILLS.md).

## Product principles

- Customer business owners control their own operations and branches.
- Business Manager vendor controls software licensing, not customer operations.
- Local business operations continue offline; online connectivity synchronizes data.
- Posted financial and stock records are corrected through traceable reversals/adjustments.
- Tenant isolation, auditability, recoverable backups, and data export are foundational.

## Developer setup

Windows is the target platform.

1. Install Node.js 22 or newer and Rust 1.89 or newer (`rustup`).
2. Windows: install the Visual Studio C++ Build Tools, the WebView2 runtime and Perl (for example Strawberry Perl; the vendored OpenSSL build needs it).
3. `npm ci`
4. `npm run desktop:dev`

| Command | What it does |
| --- | --- |
| `npm run typecheck` / `npm test` | Frontend type check and tests |
| `npm run test:native` | Rust tests for the shell and startup |
| `cargo test --manifest-path crates/business-manager-db/Cargo.toml` | Database crate tests |
| `cargo test --manifest-path crates/business-manager-operations/Cargo.toml` | Catalogue, pricing, stock and audit service tests |
| `cargo test --manifest-path crates/business-manager-<licensing, vendor, recovery, seal or sync>/Cargo.toml` | Licences, the developer's register, backup and restore, sealing, sync |
| `npm run desktop:build` | Release build and unsigned NSIS installer |
| `bash scripts/android-project.sh`, then `npm run tauri -- android build --apk` | The Android app, unsigned. Needs the Android SDK, NDK and Java 17 |

On Linux the code builds and tests run (install the Tauri WebKitGTK prerequisites), but the application stops at startup with `key_unavailable`: database key protection is implemented for Windows and Android only.

The database lives in `%LOCALAPPDATA%\com.businessmanager.desktop` as `business.db`, with its DPAPI-protected key in `database.key`. Do not delete either file. Without the key the data can be read only from a backup, with the owner's [recovery code](docs/architecture/BACKUP_AND_RECOVERY.md).

The optional central service is in [`server/`](server/README.md). The customer runs it; it is not deployed.

The developer approves customers with the [Licence Manager](licence-manager/README.md), a separate program in `licence-manager/`.

Customers get new versions inside the app. [How updates work](docs/architecture/UPDATES.md).

It also runs on Android phones. [The phone app](docs/architecture/ANDROID.md).

The app speaks English and Kiswahili. [How texts are translated](docs/architecture/LANGUAGE.md).
