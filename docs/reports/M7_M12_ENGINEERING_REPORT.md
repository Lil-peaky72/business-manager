# Milestones 7 to 12: Engineering Report

**Date:** 2026-12-30 · **Branch:** `feat/m7-m12-backend-foundations`, built on `feat/app-layout-and-sales-screens` (PR #12)
**Status:** Backend foundations for owner review. Not merged, not deployed. **No milestone is complete for users, because the new features have no screens.**

## 1. Implementation matrix

| Milestone | Implemented and tested | Implemented, not fully tested | Designed only | Blocked |
|---|---|---|---|---|
| **M6 audit** | Stock now links to purchasing and cash through ledgers; every sale payment posts to a money account | – | – | Second-person approval needs staff sign-in |
| **M7 Purchasing** | Suppliers, contacts, orders, partial deliveries, damaged goods, invoices, payments, credits, refunds, returns, statements | – | Advance payments (D-30), opening supplier debts (D-26) | Costing method (D-27) |
| **M8 Money** | Accounts, cash ledger, expenses with approval, transfers, owner money, shifts, counts, reconciliation, cash position | – | General ledger (D-11) | Cash-below-zero policy (D-28) |
| **M9 Reports** | 17 reports, permissions, branches, CSV export | Speed with several years of data | Scheduled reports | Reliable profit needs D-27 |
| **M10 Sync** | Event capture, signed exchange, service with isolated tenants, conflicts, invitations, cut-off, recovery | Long offline periods with very large queues | Handover of a branch to its own computer; several terminals on one network (D-25) | Hosting (D-29) |
| **M11 Licensing** | Signed offline licences, states, vendor tool, key rotation by key id | – | Online licensing service and vendor control centre | Policy (D-17, D-18); vendor key not made |
| **M12 Recovery** | Recovery code, checked backups, schedule, retention, restore, key change, password reset, upgrade copy, full export | Real Windows drill by a person | Off-site backup | Backup policy (D-16); code signing certificate |

## 2. What was added

| Area | Where |
|---|---|
| Migrations 7 to 11, forward-only | `crates/business-manager-db/migrations` |
| Purchasing, money, costing, reports, integrity checks | `crates/business-manager-operations` |
| Event capture and replication | `crates/business-manager-db/src/outbox.rs` |
| App side of sync | `crates/business-manager-sync` |
| Central service (Node, PostgreSQL) | `server` |
| Licences and the vendor's tool | `crates/business-manager-licensing` |
| Backup, restore, keys, export | `crates/business-manager-recovery`, `crates/business-manager-seal` |
| 73 desktop commands and the background worker | `src-tauri/src` |

Contracts: [purchasing and money](../architecture/PURCHASING_AND_MONEY_CONTRACTS.md), [reports](../architecture/REPORT_DEFINITIONS.md), [sync](../architecture/SYNC_CONTRACT.md), [licensing](../architecture/LICENSING_CONTRACT.md), [backup and recovery](../architecture/BACKUP_AND_RECOVERY.md), [frontend work to do](../architecture/FRONTEND_INTEGRATION_M7_M12.md).

## 3. How the milestones hold together

- One stock ledger, one cash ledger and one audit history serve every module. No module keeps its own copy of a balance.
- Every write goes through the same session: signed-in person, business, branch, permission, audit, all in one transaction.
- Sync reads what a transaction changed, so new features are included without extra code. A test fails when a new table is not classified.
- Backup, restore, sync recovery and System Health use the same seven record checks.
- Licensing is separate: no business service depends on it.

**The test that covers all of it:** a day of buying, paying, sending back, selling, taking back, spending and counting is recorded on a connected computer. The computer is lost. An older backup, the recovery code and the central service rebuild it on another computer, and all 17 reports are identical.

## 4. Test results

Run on Linux on 2026-12-30, on the code in this branch. All passed; none failed or was skipped.

| Suite | Tests |
|---|---|
| Database crate, with migrations and upgrades of existing data | 30 |
| Identity | 11 |
| Operations (all business services) | 73 |
| Sealing | 2 |
| Licensing, with the vendor's real program | 6 |
| Backup and recovery, on real encrypted files | 12 |
| Two computers against the real service and PostgreSQL | 6 |
| Central service | 14 |
| Desktop app over its real command layer | 19 |
| Frontend | 43 |
| **Total** | **216** |

Formatting and lint checks are clean for all seven crates. `src-tauri` itself is not under the lint check: `access_control.rs` from Milestone 4 has three older style warnings that were left alone.

Windows, the installer and its launch check run in GitHub Actions; the pull request shows their result. DPAPI is tested there, and replaced by a test double on Linux.

**Not tested:** a person using the features, a real second Windows computer, power cuts, network drives, large amounts of data, a hosted service.

## 5. Security review

| Control | State |
|---|---|
| Records encrypted at rest (SQLCipher, random key, Windows DPAPI) | Exists since Milestone 3; key change added |
| Recovery without the vendor | Added: generated 160-bit code, Argon2id (64 MiB, 3 passes), XChaCha20-Poly1305 |
| Altered backup detected | Added and tested |
| Permission and branch checks in the backend | Every new service; refusals are audited |
| Separation of duties | Orders, expenses and count differences refuse the same person, except the owner |
| Tamper-evident history | Hash chain checked in System Health, backup and restore |
| Tenant isolation in the service | Forced row-level security with a role that cannot bypass it; tested across businesses |
| Forged, repeated or altered messages | Ed25519 signatures both ways, nonces, sequence and hash; tested |
| Secrets in the webview, logs or repository | None. Password hashes never leave the computer |
| Webview | Strict content policy; only the app's own commands and four window actions |
| Known vulnerabilities on 2026-12-30 | `npm audit` 0 (app and service); `cargo audit` 0, with 3 unmaintained packages used only on Linux |

**Found and fixed during this work**

1. Creating a branch on a connected computer made money accounts that belong to the other computer. They are now made by that computer.
2. A held-back record made everything that depends on it fail, and blocked receiving. Dependent records now wait with it.
3. A computer holding several branches could connect and leave the other branches without a computer. This is now refused.
4. Files left by an interrupted backup or restore are cleared at the next start.

## 6. Remaining risks before real use

| Risk | Needed |
|---|---|
| **Only the owner can sign in.** Roles, approvals by a second person and staff reports have no effect until staff can | Staff accounts with passwords, set and reset by the owner |
| New features have no screens, including backup | Build in this order: recovery code and backup, restore before sign-in, suppliers and purchasing, money, reports, computers |
| The installer is not signed, so Windows warns the user | A code signing certificate (paid; owner decision) and automatic signing |
| No update mechanism | Signed updates, with a rollback plan |
| Whoever administers the service's database could read records | Decide D-29; consider encrypting record contents for the business |
| The service trusts a connected computer to have checked its user's permissions | Accept, or check permissions again in the service |
| A stolen connected computer keeps working offline until it is cut off and next online | Accept and state plainly; Windows disk encryption advised |
| One vendor key signs all licences | Offline copy and a tested key change |
| Restoring needs the paper code | Teach it at setup; repeat the drill |
| Speed with years of records is unknown | Test with a realistic amount before the pilot |
| Licence texts of all Rust packages are not collected in the installer | Generate the full list before distribution |

## 7. Windows installer readiness

Ready: per-user installation, offline WebView2, single running copy, content policy, launch check with two starts in CI, licence notices for SQLCipher, OpenSSL, Lucide and Mozilla's certificates.
Not ready: code signing, updates, uninstall behaviour checked by a person (records must stay), test on the oldest Windows version to be supported (D-21).

## 8. Decisions for the owner

1. Approve the [added permissions and default grants](../product/USER_ROLES_AND_PERMISSIONS.md).
2. Costing method (D-27).
3. Backup frequency and number of copies to suggest (D-16).
4. Licence term, grace and what a lapsed licence limits, if anything (D-17, D-18).
5. Hosting and administration of the central service (D-29).
6. Cash below zero (D-28) and advance payments (D-30).

Migrations 7 to 11 become permanent once a version containing them is used with real records.
