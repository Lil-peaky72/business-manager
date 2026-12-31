# Business Manager — Open Decisions

**Status:** Active product decision register carried forward after Milestone 1 closure. Open items remain unresolved until explicitly decided; do not silently convert proposals into approved behavior. Product decisions belong to the owner; legal/accounting claims require reliable evidence and appropriate review.

Statuses: Open, Proposed, Decided, Deferred.

| ID | Decision required | Options / impact | Proposed default or guardrail | Status |
|---|---|---|---|---|
| D-01 | Base currency | TZS-only or configurable per business; affects money/reporting | TZS default, currency explicit; no multi-currency accounting in MVP | Proposed |
| D-02 | Tax configuration and required transaction-document content | Configurable charges/labels and the fields a business needs; affects document design and reporting | Do not invent rates or make unverified legal claims | Open |
| D-03 | Offline transaction-document numbering | Device-prefixed sequence, preallocated ranges, global ID, single issuer | Global internal ID plus approved human reference strategy | Open |
| D-04 | Negative stock | Block, override, flag, backorder | Block by default; exception only by explicit policy | Open |
| D-05 | Concurrent offline sales | Device allocation, provisional oversell, conflict workflow | No silent overwrite; explicit allocation/conflict resolution | Open |
| D-06 | Pilot branch count | Single active branch or multi-branch pilot | Model multi-branch from start; pilot count owner decision | Open |
| D-07 | Sync in first pilot | Local single-device pilot first or multi-device sync pilot | Do not call local-only prototype production-ready | Open |
| D-08 | Customer-specific pricing | Quantity tiers only or customer price lists | Quantity tiers first unless pilot validates need | Open |
| D-09 | Credit policy | Balance tracking, limits/due dates, approval | Reliable balances and allocations; limits/approval configurable | Open |
| D-10 | Unit precision and rounding | Integer-only per product or decimal precision | Precision is set per product and unsupported fractions are refused. Money is rounded half-up to the cent, once per line. Approved by the owner on 2026-12-29 | Decided |
| D-11 | Accounting depth | Operational controls or full double-entry GL | Source transactions/balances first; GL requires reviewed scope | Open |
| D-12 | Supplier returns | MVP or defer with workaround | Validate with pilot | Open |
| D-13 | Payment methods/integrations | Manual references or live integrations | Manual cash/bank/mobile-money references first; no paid API without approval | Proposed |
| D-14 | Language | English or English + Kiswahili | Both, chosen by each person. Decided by the owner on 2026-12-30. He reads the Kiswahili words before release | Decided |
| D-15 | Printers/hardware | Standard Windows printing or device-specific integration | Standard print/export first; identify pilot hardware before integration | Proposed |
| D-16 | Backup policy | Manual export, scheduled local, encrypted cloud, combination | Encrypted backups to a folder the owner chooses; the screen suggests every day and the last 30. Off-site copies are the owner's own | Proposed |
| D-17 | Licence revalidation/grace | Signed offline validity, grace window, restricted activation | During the last month a notice appears every day so the customer can download their information; then the app closes for daily work. Decided by the owner on 2026-12-30. The days allowed after the end are set for each licence | Decided |
| D-18 | Licence limits/device transfer | Branch/device/user/module limits and lost-device handling | The developer sets limits for each customer by hand. Passing one is shown and stops nothing. A replaced computer keeps working and is added on request | Proposed |
| D-19 | Support access | Time-limited support session, diagnostic bundle, screen share | Customer authorization, least privilege, expiry and audit | Proposed |
| D-20 | Local authentication/recovery | Local credentials, online identity with offline cache, hybrid | Design offline login and recovery together in architecture | Open |
| D-21 | Windows support | Windows versions, minimum hardware and display sizes | Verify lifecycle and pilot devices before commitment | Open |
| D-22 | Retention/deletion | Owner archive/export/delete and legal retention | Never delete solely due to licence expiry; seek legal review | Open |
| D-23 | Demo data | No demo or isolated labelled demo tenant | Sample data visibly labelled and isolated | Proposed |
| D-24 | Pilot validation | Owner test, consenting pilot customer, structured interviews | Validate real wholesale workflows with consent | Open |
| D-25 | Multiple PCs in one location without internet | Independent local databases, local-network host/server, or another coordination model; affects availability, stock visibility and recovery | Do not assume devices share data while disconnected; define the operating model before architecture | Open |
| D-26 | Existing-business opening balances and migration | Manual entry, spreadsheet import, controlled opening events, or staged migration for customer debts, supplier debts, stock and cash | Preserve source, date, amount/quantity, approval and opening-event traceability; opening stock, cash, customer debts and supplier debts are entered by hand or imported from Excel, all rows or none. Approved by the owner on 2026-12-30 | Decided |
| D-27 | Inventory costing method | Weighted average, FIFO or another reviewed method; affects stock value, cost of goods sold and gross margin | The customer chooses moving average or FIFO. Decided by the owner on 2026-12-30. Figures stay labelled as estimates | Decided |
| D-28 | Cash below zero | Refuse, warn or allow when a cash account would go below zero | Refused for cash, allowed for bank and mobile money | Open |
| D-29 | Who hosts and administers the central service | Vendor, customer or a hosting company; whoever administers its database could read customers' records | The customer hosts and controls it, including customer records; the vendor has no access. Decided by the owner on 2026-12-30 | Decided |
| D-30 | Advance payments to suppliers | Allow money paid before an invoice, or refuse | Refused | Open |
| D-31 | Staff accounts | Who adds staff and gives roles | The customer: the owner, or a role trusted with *Assign roles* for the whole business. Decided by the owner on 2026-12-30 | Decided |
| D-32 | Trial before approval | Days a new business may work without a licence | 14 days. Decided by the owner on 2026-12-30 | Decided |
| D-33 | Notices to the vendor | Whether the app tells the vendor that it is in use | When a business starts, when its trial ends, and once a week. Only the name, computer number and version, and the customer is told. Decided by the owner on 2026-12-30 | Decided |
| D-34 | Updates | By hand, a notice only, or from inside the program | From inside the program, only when someone there agrees, after a copy of the records. The developer publishes each version himself. Decided by the owner on 2026-12-30 | Decided |
| D-35 | Phones | Whether the program also runs on phones | Android, the same program with screens that fit, given out as a file (APK), not through Google Play. Asked for by the owner on 2026-12-30 | Decided |
| D-36 | Where the central service runs | A computer in the main shop that is always on, a rented server, or none | None: each phone and computer without it keeps its own records. It has a running cost, so nothing was rented. The app now also explains how the customer makes the service in their own free Supabase account | Open |

## Approval checklist
- [ ] Owner reviews impact of each decision.
- [ ] Decisions blocking Milestone 2 are resolved.
- [ ] Deferred decisions have safe interim behavior.
- [ ] Proposed defaults are not treated as approved without confirmation.
- [ ] Claude review findings are mapped to decisions or documented resolutions.