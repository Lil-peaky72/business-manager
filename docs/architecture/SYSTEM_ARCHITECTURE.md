# Business Manager — System Architecture

**Status:** Proposed for owner review. Not approved. No implementation exists.
**Baseline:** Milestone 1 closure, commit 92b10ed.
**Companions:** [Database](DATABASE_DESIGN.md), [Sync](SYNC_ARCHITECTURE.md), [Security](SECURITY_ARCHITECTURE.md), [Licensing](LICENSING_ARCHITECTURE.md), [Decisions](ARCHITECTURE_DECISIONS.md), [Acceptance](MILESTONE_2_ACCEPTANCE_CRITERIA.md).

## 1. Shape of the system

One Windows application runs in one of two modes:

- **Hub:** owns the local database for one location. A single-PC shop is a hub with no terminals.
- **Terminal:** another PC in the same shop. It sends commands to the hub over the local network and keeps no business database.

The multi-PC arrangement is **OPEN — OWNER DECISION REQUIRED** (D-25, ADR-03). This design recommends the hub.

```mermaid
flowchart LR
  subgraph Shop["One location, works without internet"]
    T1["Terminal PC"] -- "LAN, mutual TLS" --> H
    T2["Terminal PC"] -- "LAN, mutual TLS" --> H
    H["Hub PC: app + encrypted SQLite"]
  end
  H -- "HTTPS when online" --> S["Sync API"]
  S --> P[("PostgreSQL")]
  H -- "activation and renewal" --> L["Licensing service"]
  H -- "signed update check" --> U["Release files"]
  H --> B[("Backup on a second device")]
```

## 2. Desktop application

```mermaid
flowchart TB
  UI["React + TypeScript UI (webview)"] -- "typed commands only" --> CMD["Command layer (Rust)"]
  LAN["LAN listener (hub mode)"] --> CMD
  CMD --> AUTH["Session and permission check"]
  AUTH --> DOM["Domain services: sales, stock, payments, cash, purchasing"]
  DOM --> DB[("SQLite")]
  DOM --> OUT["Outbox"]
  SYNC["Sync worker"] --> OUT
  BAK["Backup worker"] --> DB
```

| Layer | Owns | Must not |
|---|---|---|
| UI | Screens, input help, display formatting, visible sync state | Run SQL, decide permissions, compute posted totals |
| Command layer | One named command per business action, input validation | Expose generic query or execute commands |
| Domain services | Rules, money and quantity arithmetic, one atomic transaction per action | Call the network |
| Storage | Schema, constraints, migrations, encryption | Allow edits to posted rows |
| Workers | Sync, backup, licence renewal, updates | Block a sale |

Terminals and the hub's own UI use the same commands, so permission checks are identical.

The UI may show a preview total. The hub recalculates and the recalculated figure is the one posted.

## 3. Central server

A small TypeScript API with PostgreSQL. Its responsibilities:

1. Authenticate devices and accept signed events exactly once.
2. Check tenant, branch and device authority.
3. Apply events to per-business tables and record exceptions for review.
4. Serve each hub the changes it is entitled to.
5. Give the owner remote visibility of synced data.

It does not post sales on a hub's behalf, rewrite accepted events, or act as a prerequisite for daily work.

The licensing service is a separate deployable unit with its own database and credentials. It stores business identity and licence metadata only.

**OPEN — OWNER DECISION REQUIRED:** hosting provider, cost, data location and operating model (ADR-09). No paid service or hosting region is approved. Obtain qualified Tanzanian legal and accounting review of applicable requirements before selecting hosting, processing real customer data or finalizing transaction-document content. This architecture makes no claim of legal compliance and does not interpret legislation.

## 4. Authentication and authorization boundaries

| Boundary | Who proves identity | Where authority is decided |
|---|---|---|
| UI to command layer | Named user (local credential) | Hub |
| Terminal to hub | Paired device certificate and named user | Hub |
| Hub to sync API | Device key | Server: tenant, branch, device status |
| Hub to licensing | Installation key and licence | Licensing service |
| Vendor staff | Vendor accounts with second factor | Licensing service only, by default |

## 5. Offline operation

| Function | Hub offline from internet | Terminal cannot reach hub |
|---|---|---|
| Sales, payments, returns, stock, cash | Works | Cannot post. Says so plainly; keeps the draft on screen |
| Reports | Works on local data, shows last sync | Unavailable |
| Other branches' latest figures | Shows last synced values with their time | Unavailable |
| Licence activation of a new installation | Unavailable | Not applicable |
| Updates, cloud backup, remote view | Deferred | Not applicable |

The hub is a single point of failure for its location. Mitigation: backups and a documented replacement procedure. Automatic hub failover is excluded because two writers during a network split would break stock integrity.

## 6. Synchronization and licensing

See [SYNC_ARCHITECTURE.md](SYNC_ARCHITECTURE.md) and [LICENSING_ARCHITECTURE.md](LICENSING_ARCHITECTURE.md). A licence problem never blocks reading, export, backup or restore.

## 7. Backup and recovery

| Item | Design |
|---|---|
| Method | SQLite online backup API, never a file copy of a live database |
| Format | Encrypted with a key derived from an owner recovery passphrase, plus manifest and checksum |
| Targets | A second physical device. Off-device cloud copy is OPEN (D-16) |
| Schedule | Automatic daily and before every migration or update. Frequency and maximum data loss are OPEN |
| Verification | Each backup is reopened and integrity-checked. Restore drill before pilot |
| Warning | Visible alert when the last good backup is older than the approved limit |
| Restore | Creates a new device identity and sequence epoch (see sync §9) |

Unsynced, un-backed-up work is lost if the hub is destroyed. The product must say this.

## 8. Updates and releases

- Windows installer built from a tagged commit. Tauri's updater verifies its own signature on each update; the private update key stays offline from the application and is backed up, since losing it stops updates.
- Authenticode code signing is separate and normally costs money: **OPEN — OWNER DECISION REQUIRED**. Without it, expect Windows warnings.
- Updates are offered, never forced mid-shift. Order: backup, migrate, verify, then open. A failed migration restores the backup.
- Terminals must match the hub's protocol version; the hub updates first.
- The server accepts the current and previous event schema versions, so a branch that was offline can still upload.
- The installer must work offline, including the WebView2 runtime. Supported Windows versions are OPEN (D-21).

## 9. Vendor support boundary

No standing access, remote backdoor or vendor account inside a tenant. Default support uses a diagnostic bundle the owner previews and sends, containing versions, error codes and sync counters, no business records. Any access to data follows [Security §9](SECURITY_ARCHITECTURE.md#9-vendor-support-access).

If the vendor hosts the central database, its operators are technically able to reach it. See ADR-10.

## 10. Stack assessment

| Choice | Verdict | Reason and condition |
|---|---|---|
| Tauri 2 | Suitable | Small installer, signed updater. Confirm on the lowest pilot PC |
| React + TypeScript | Suitable | Matches the prototype direction and project skills |
| SQLite | Suitable | Use a build with the 2026 WAL-reset fix (3.51.3 or later, or a patched backport); this also applies to SQLCipher |
| Tauri SQL plugin from the webview | Not suitable | Puts SQL and transaction control in the UI layer |
| Rust for local domain logic | Recommended addition | One trusted process for database, LAN listener and keys (ADR-02) |
| PostgreSQL | Suitable | Row-level security supports tenant isolation |
| TypeScript API | Suitable | Validates and stores facts; does not duplicate every local rule |
| Event/outbox sync | Suitable | Required by FR-16 and FR-17 |

## 11. Delivery order implied by the architecture

A recommendation, not a scope change: (1) single hub with backup and restore; (2) LAN terminals; (3) central sync and second branch. Event identifiers and the outbox exist from the first build. Which of these the pilot needs is OPEN (D-06, D-07, D-25).
