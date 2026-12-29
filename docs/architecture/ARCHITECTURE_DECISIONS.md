# Business Manager — Architecture Decisions

**Status:** All entries are proposals until the owner approves them.

## 1. Decision records

| ADR | Decision | Alternatives rejected | Trade-off accepted | Status |
|---|---|---|---|---|
| 01 | Tauri 2, React, TypeScript, SQLite, PostgreSQL, TypeScript API | Electron (larger); web-only (fails offline) | Two languages | Proposed |
| 02 | Local domain logic and database access in Rust | TypeScript in webview (unsafe writes); Node sidecar sharing TypeScript with server (second runtime to package and secure) | Rust is harder to review; shared test vectors needed for arithmetic | Proposed |
| 03 | One hub per location; terminals are thin clients | Peer-to-peer replicas (oversell, conflicts); shared database file on a network folder (corruption risk); cloud-only (fails offline) | Hub failure stops the shop until replaced | **OPEN — OWNER DECISION REQUIRED** (D-25) |
| 04 | Each stock location and cash register has exactly one writing hub | Any device writes any stock | Selling another branch's stock needs a transfer | Proposed |
| 05 | Sync immutable signed business events through outbox and inbox | Row replication; last-write-wins | More code than table copying | Proposed |
| 06 | Stock ledger is authoritative; balances are a rebuildable projection | Stored mutable quantity only | Extra table to keep consistent | Proposed |
| 07 | Money in integer minor units; quantities in integer scaled base units; UUIDv7 keys | Floating point; auto-increment keys | Explicit scaling everywhere | Proposed |
| 08 | SQLCipher encryption, key protected by Windows DPAPI, separate recovery passphrase | Unencrypted file | Lost passphrase plus lost PC means lost backups | Proposed |
| 09 | Server hosting | To be chosen | Cost and legal location | **OPEN — OWNER DECISION REQUIRED** |
| 10 | Server data is readable by the server application, with restricted and audited operator access | End-to-end encryption (server could not validate or report) | Vendor-as-host has technical access | **OPEN — OWNER DECISION REQUIRED** |
| 11 | Ed25519-signed licence file, verified offline | Online check on every start (fails offline) | Revocation is delayed; a patched binary can bypass | Proposed |
| 12 | Additive, forward-only migrations with backup first | Automatic down-migrations | Rollback means restoring | Proposed |

## 2. Owner decisions needed

Each row is **OPEN — OWNER DECISION REQUIRED**. The safe interim keeps design work moving and is not approval.

| Ref | Question | Recommendation | Safe interim | Blocks |
|---|---|---|---|---|
| D-25 | Multi-PC model | Hub and terminals | Single PC | LAN work |
| D-04, D-05 | Negative stock and concurrency | Block at the owning hub; no override in pilot | Block | Sales posting |
| D-06, D-07 | Branches and sync in pilot | One branch, sync later | Build identifiers and outbox | Server work |
| ADR-09 | Host, budget, location | Decide after legal advice | No server | Sync, activation |
| ADR-10 | May the vendor host readable data? | Yes, with contract and audit | No upload of real data | Sync pilot |
| D-27 | Costing method | Weighted average, reviewed by an accountant | Capture unit cost, publish no margin | Valuation |
| D-26 | Opening balances and import | Controlled opening documents | Schema supports them | Pilot go-live |
| D-03 | Document numbering | Hub code plus sequence | Same, marked provisional | First real sale |
| D-02 | Tax configuration and document content | Configurable tax codes, no seeded rates | Tax fields nullable | Real documents |
| D-10 | Quantity precision and rounding | Per product; half-up per line | **Decided:** recommendation approved by the owner on 2026-12-29 | — |
| D-16 | Backup frequency and off-device copy | Daily plus off-site | Daily to second device | Real data |
| D-17, D-18 | Grace, limits, transfers | See [Licensing §4](LICENSING_ARCHITECTURE.md#4-policy-decisions) | No invented values | Licensing build |
| D-20 | Local sign-in and recovery | Local credentials and recovery code | Same | Access build |
| New | Code-signing certificate (paid) | Buy before wider distribution | Unsigned pilot | Distribution |
| New | Should this repository be public? | Make private before licensing code is written | No secrets in repository | Licensing build |
| New | Returns and payments at a branch other than the original | Require the online check | Original branch only | Multi-branch |
| New | Do branches see a shared customer balance? | Balance and open references only | Own branch only | Multi-branch |
| New | Who may edit shared master data offline? | One designated location | Same | Multi-branch |
| New | Maximum age of offline permissions on a branch hub | Set from real outage lengths | No invented value | Multi-branch |

D-01, D-08, D-09, D-11 to D-15, D-19, D-21 to D-24 remain as recorded in [OPEN_DECISIONS.md](../product/OPEN_DECISIONS.md). This design does not change them.

## 3. Findings against the approved baseline

Reported for the owner. No Milestone 1 document was changed.

| No. | Finding | Kind | Proposed handling |
|---|---|---|---|
| F-1 | "Block negative stock" (D-04) cannot be guaranteed if two disconnected devices write the same stock | Technical impossibility under that topology | ADR-03 and ADR-04 remove the second writer |
| F-2 | Pilot gate 11 and AC-59 need a sync server, while D-07 allows a local-only pilot and no hosting is approved | Contradiction | Split gates into local pilot and sync release |
| F-3 | A disconnected device cannot learn of revocation | Technical limit, already noted in D-17 | Bounded offline validity |
| F-4 | AC-37 allows a privileged over-return with no permission defined | Gap | Deny in pilot |
| F-5 | "Void" appears in roles but has no workflow or criterion | Gap | Model as a reversal; owner defines eligibility |
| F-6 | A person with administrator access to the PC can destroy or replace local audit history | Technical limit | Tamper evidence and off-device copies, not tamper proofing |
| F-7 | The independent review was delivered on a separate, unmerged Milestone 1 review branch; it is not part of the approved `main` baseline. The owner sign-off records acceptance of the review, while the separate branch remains outside this architecture change | Repository provenance / scope boundary | Keep the approved Milestone 1 sign-off as the authority record. Do not merge the divergent review branch wholesale or import material outside the approved product scope |
| F-8 | Tanzanian legal, tax, accounting, privacy, hosting and document obligations have not been independently established in this architecture exercise | Unverified external requirement | Make no compliance claim or legal interpretation. Keep hosting and document-content choices open pending qualified local advice; do not encode assumptions as product requirements |

## 4. Legal and external-review boundary

This architecture is a technical proposal, not a legal or accounting opinion. It does not interpret Tanzanian statutes or claim compliance. Before a real-business pilot, obtain qualified local advice on applicable transaction-document content, tax treatment, record retention, privacy, data transfers, hosting location and incident duties. Record the resulting owner decisions in the product decision register. Until then, no statutory conclusion, tax rate, mandatory server location or document requirement is assumed.

## 5. Risk register

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Hub PC lost or failed | Medium | High | Second-device backup, restore drill |
| Power cuts corrupt or lose work | High | High | WAL with full synchronous, fixed SQLite build, UPS advice |
| Owner loses recovery passphrase and PC | Medium | High | Printed recovery kit, periodic verification |
| LAN unreliable or misconfigured | Medium | Medium | Pairing wizard, clear hub status, single-PC fallback |
| Rust review weakness in AI-assisted work | Medium | High | Small command surface, property tests, human review of money and sync code |
| Licence check bypassed by patching | Medium | Medium | Accept; do not punish honest users to prevent it |
| Server cost or legal hosting constraint | Medium | High | Local product works without the server |
| Single vendor signing key lost | Low | High | Offline backup, key identifiers for rotation |
