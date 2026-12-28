# Business Manager — Open Decisions

**Status:** Active Milestone 1 decision register. Do not silently convert proposals into approved behavior. Product decisions belong to the owner; legal/accounting claims require reliable evidence and appropriate review.

Statuses: Open, Proposed, Decided, Deferred.

| ID | Decision required | Options / impact | Proposed default or guardrail | Status |
|---|---|---|---|---|
| D-01 | Base currency | TZS-only or configurable per business; affects money/reporting | TZS default, currency explicit; no multi-currency accounting in MVP | Proposed |
| D-02 | Tax and statutory invoices | Configurable tax labels vs verified local compliance; affects invoice/legal exposure | Never invent rates or claim TRA/EFD compliance; research exact requirements | Open |
| D-03 | Offline invoice numbering | Device-prefixed sequence, preallocated ranges, global ID, single issuer | Global internal ID plus approved human reference strategy | Open |
| D-04 | Negative stock | Block, override, flag, backorder | Block by default; exception only by explicit policy | Open |
| D-05 | Concurrent offline sales | Device allocation, provisional oversell, conflict workflow | No silent overwrite; explicit allocation/conflict resolution | Open |
| D-06 | Pilot branch count | Single active branch or multi-branch pilot | Model multi-branch from start; pilot count owner decision | Open |
| D-07 | Sync in first pilot | Local single-device pilot first or multi-device sync pilot | Do not call local-only prototype production-ready | Open |
| D-08 | Customer-specific pricing | Quantity tiers only or customer price lists | Quantity tiers first unless pilot validates need | Open |
| D-09 | Credit policy | Balance tracking, limits/due dates, approval | Reliable balances and allocations; limits/approval configurable | Open |
| D-10 | Unit precision | Integer-only per product or decimal precision | Define precision per unit/product; reject unsupported fractions | Open |
| D-11 | Accounting depth | Operational controls or full double-entry GL | Source transactions/balances first; GL requires reviewed scope | Open |
| D-12 | Supplier returns | MVP or defer with workaround | Validate with pilot | Open |
| D-13 | Payment methods/integrations | Manual references or live integrations | Manual cash/bank/mobile-money references first; no paid API without approval | Proposed |
| D-14 | Language | English or English + Kiswahili | English-first, localization-ready; confirm launch need | Open |
| D-15 | Printers/hardware | Standard Windows printing or device-specific integration | Standard print/export first; identify pilot hardware before integration | Proposed |
| D-16 | Backup policy | Manual export, scheduled local, encrypted cloud, combination | Local backup/export for prototype; approve off-device backup before production | Open |
| D-17 | Licence revalidation/grace | Signed offline validity, grace window, restricted activation | No invented interval; revocation cannot reach disconnected device immediately | Open |
| D-18 | Licence limits/device transfer | Branch/device/user/module limits and lost-device handling | Business-level licence; exact limits/transfer process owner decision | Open |
| D-19 | Support access | Time-limited support session, diagnostic bundle, screen share | Customer authorization, least privilege, expiry and audit | Proposed |
| D-20 | Local authentication/recovery | Local credentials, online identity with offline cache, hybrid | Design offline login and recovery together in architecture | Open |
| D-21 | Windows support | Windows versions, minimum hardware and display sizes | Verify lifecycle and pilot devices before commitment | Open |
| D-22 | Retention/deletion | Owner archive/export/delete and legal retention | Never delete solely due to licence expiry; seek legal review | Open |
| D-23 | Demo data | No demo or isolated labelled demo tenant | Sample data visibly labelled and isolated | Proposed |
| D-24 | Pilot validation | Owner test, consenting pilot customer, structured interviews | Validate real wholesale workflows with consent | Open |

## Approval checklist
- [ ] Owner reviews impact of each decision.
- [ ] Decisions blocking Milestone 2 are resolved.
- [ ] Deferred decisions have safe interim behavior.
- [ ] Proposed defaults are not treated as approved without confirmation.
- [ ] Claude review findings are mapped to decisions or documented resolutions.