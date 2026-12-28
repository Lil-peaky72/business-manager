# Business Manager — Security Architecture

**Status:** Proposed for owner review. No control has been implemented or tested.

## 1. Threats considered

| Threat | Main controls |
|---|---|
| Stolen or lost PC | Database and backup encryption, user sign-in, revocation |
| Dishonest or dismissed staff | Least privilege, immutable records, audit, disable |
| Stranger on the shop network or Wi-Fi | Pairing, mutual TLS |
| Tenant or branch data leak on server | Forced row-level security, scoped queries, tests |
| Tampered sync data | Device signatures, hashes |
| Malicious update | Signed updates |
| Vendor overreach | No default access, consent, audit |

Not defended against: a Windows administrator who fully controls the hub can delete data or bypass local checks. Detection relies on off-device copies.

## 2. Authentication

- Named users only. Local verification so sign-in works offline.
- Passwords hashed with Argon2id using a per-user salt; parameters no weaker than current OWASP guidance, tuned on the lowest pilot PC. A short PIN may unlock an already signed-in session only, never approve high-risk actions alone.
- Increasing delay and lockout after failures; no default passwords.
- Owner recovery: a one-time recovery code set at business creation and kept offline by the owner. Staff passwords are reset by the owner or delegate. The vendor cannot reset either. **OPEN** (D-20).
- Remote owner sign-in requires a second factor if a web view is approved.

## 3. Authorization

- Role-based bundles of permission codes, scoped to business, branch, location or register.
- Checked in the command layer on the hub and again on the server. The UI only hides.
- Deny by default. A denied command changes nothing.
- No user can grant a permission or scope they do not hold.
- Permission codes follow the [approved catalogue](../product/USER_ROLES_AND_PERMISSIONS.md). Codes needed for backup, restore, reversal and opening balances are not in it; until the owner adds them they are owner-only.
- Approval by a second person uses that person's own credential on the same screen. Self-approval needs an explicit owner setting and is audited.
- Offline permissions expire after an approved maximum age without server contact (branch hubs only). The age is **OPEN**.

## 4. Tenant and branch isolation

See [Database §10](DATABASE_DESIGN.md#10-tenant-isolation-and-branch-access). Automated tests must try cross-tenant and cross-branch access through every command, endpoint, export and pull.

## 5. Devices

```mermaid
sequenceDiagram
  participant O as Owner
  participant H as Hub
  participant T as New terminal
  O->>H: Add device
  H-->>O: One-time code and hub certificate fingerprint
  O->>T: Enter code
  T->>H: Public key over TLS, proof of code
  H->>H: Check limit, store key, audit
  H-->>T: Client certificate
```

The code is short-lived and single-use. Pairing must use a protocol that binds the code to the TLS channel so it cannot be guessed offline or relayed. Hubs register with the server using their own key pair. Revocation takes effect at once on the LAN and at next contact elsewhere.

## 6. Data protection

- SQLite encrypted with SQLCipher (the build must include the WAL-reset fix).
- The database key is random and protected with Windows DPAPI for the account that runs the hub, and also wrapped by the owner recovery passphrase. Moving to a new PC uses the passphrase.
- Terminals hold no business database.
- Recommend BitLocker where the Windows edition allows.
- Windows firewall opens the hub port to the private network only.

## 7. Communication, sessions, secrets

- TLS 1.2 or later everywhere; certificate validation is never disabled. LAN uses a per-hub local authority pinned at pairing.
- Sessions are random server-side identifiers held by the hub, bound to device and user, with idle lock and absolute expiry. Changing role or disabling a user ends sessions immediately on that hub.
- Webview: strict content security policy, no remote content, minimal Tauri capabilities, no generic shell, file or SQL commands.
- Escape all exported and printed text; neutralise spreadsheet formula prefixes in CSV.
- Secrets: never in the repository, logs or installer. Licence signing and update signing keys are separate from each other and from server credentials, held only by the vendor, with offline backups. The app contains public keys only.

## 8. Audit

Audited: sign-in failures, user and role changes, price and discount overrides, credit overrides, reversals, returns, refunds, adjustments, shift close, settings, export, backup, restore, device changes, support grants. Entries are append-only and hash-chained; the chain head is included in backups and sync, so later rewriting is detectable against an earlier copy. Reading the audit log needs `audit.view`.

## 9. Vendor support access

```mermaid
stateDiagram-v2
  [*] --> None
  None --> Requested: vendor asks with purpose and scope
  Requested --> Active: owner approves with expiry
  Requested --> None: owner declines
  Active --> None: expiry or owner revokes
```

- Order of preference: redacted diagnostic bundle, then screen sharing the owner controls, then a time-limited data grant.
- A grant names scope, branches, expiry and purpose; it is read-only unless separately authorized; every access is logged where the owner can see it.
- Server operator access, if the vendor hosts, is limited to named people, logged, and covered by written terms. The design cannot make it impossible (ADR-10).

## 10. Backup protection

Encrypted and authenticated; passphrase never stored with the backup; restore requires owner authority, warns about overwritten work and is audited. Export produces readable files, so the screen must warn that they are not encrypted.

## 11. Privacy and legal

The system holds personal data of customers, suppliers and staff. Registration, retention, transfer outside Tanzania and breach handling under the Personal Data Protection Act need legal review before real data is processed. Retention is **OPEN** (D-22). No compliance is claimed.
