# Business Manager — Security Architecture

**Status:** Proposed for owner review. Which controls exist, and which are still missing, is in the [Milestones 7 to 12 report](../reports/M7_M12_ENGINEERING_REPORT.md#5-security-review).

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



## 7A. Key and certificate lifecycle

**Database encryption key and Windows DPAPI**
- Generate a random data-encryption key per business database. Protect it with two independent wrappers: Windows DPAPI scoped to the dedicated Windows account on the hub, and a key-encryption key derived from the owner's recovery passphrase using a memory-hard KDF with a unique salt and recorded parameters. Store wrappers and KDF metadata, never the plaintext key or passphrase.
- Normal startup unwraps through DPAPI. A move to a replacement PC or Windows account requires the recovery passphrase to unwrap the recovery copy, then creates a new DPAPI wrapper on that machine. Do not copy DPAPI-protected material and assume it will work under another account or PC.
- Passphrase change requires an authenticated owner session plus either the current passphrase or a working DPAPI-unwrapped database key. Re-wrap the same database key with a newly derived key, verify the new wrapper, then retire the old wrapper. This is not database re-encryption.
- Database-key rotation generates a new random key, performs an online-safe full database re-encryption under an exclusive maintenance lock, writes new DPAPI and recovery wrappers, verifies database integrity and a test read, then retires the old key. Keep the pre-rotation encrypted backup until the new backup and restore path are verified.
- If both the DPAPI recovery path and the owner's recovery passphrase are unavailable, encrypted backups cannot be promised recoverable. State this plainly; do not provide a vendor bypass.

**Device and TLS certificates**
- Each hub and terminal has a distinct private key generated on that device and protected by the OS. Private keys never leave the device. Certificates carry device identity, business, branch, key identifier, validity and issuer.
- Renew before expiry while online. The server issues a replacement certificate after authenticating the current device; trust both old and new certificates during a bounded overlap, confirm successful use of the new certificate, then revoke the old one. The exact renewal window and offline grace are owner decisions; never silently disable certificate validation.
- LAN hub certificate rotation is announced to paired terminals over the existing authenticated channel. Terminals pin the new certificate/key only after proof of possession and an audited rotation event. If the old key is unavailable, require owner-authorized re-pairing with a one-time code bound to the TLS session.

**Compromise response**
- On suspected device compromise, mark the device revoked at the hub immediately; publish revocation to the server at next connectivity; terminate its sessions; reject new commands; quarantine its future sync uploads for owner review; and preserve its already accepted events.
- If a hub key or database key may be exposed, isolate the hub, revoke its certificate, rotate affected credentials/keys, restore from a verified backup to a clean device, replay accepted events and reconcile stock/cash before reopening. Record the incident and all recovery actions in the audit log.
- Vendor licence-signing and update-signing keys have separate offline backups, key IDs and rotation schedules. Publish a signed trust bundle containing current and retiring public keys; issue new signatures with the new key; retain old public keys to verify still-valid historical artefacts until the owner-approved retirement date. If a private signing key is compromised, revoke its key ID in a signed trust update and reissue affected licences/updates. Never place a private key in the client.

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
