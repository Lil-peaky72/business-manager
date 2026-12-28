# Milestone 1 Independent Requirements Review

Reviewer: Claude (independent requirements analyst). Date: 28 December 2026. Baseline reviewed: commit a88f536 on main (all six documents in docs/product, AGENTS.md, README.md, the two project-specific skills, UPSTREAM_SKILLS.md). The three imported UI and React skills were not reviewed, as they do not bear on requirements.

Official documents were not changed. Recommendations are proposals, not decisions. This is not legal or tax advice.

## 1. Executive assessment

The baseline is a sound frame: the ownership boundary, immutable posted records, the stock ledger, idempotent sync and licence-independent export are clear and consistent. It is not ready for Milestone 1 approval.

Five matters should be settled first:

1. Whether the product can lawfully be used to bill sales without fiscal-device integration (R-01).
2. How several computers in one shop work without internet, and whether the pilot syncs at all (O-01, O-02).
3. Go-live opening balances and inventory costing (R-03, R-04).
4. What happens when offline devices break a stock rule (F-01).
5. Backup before real data is used (O-03), with a smaller first increment (M-01).

Findings: 8 Critical, 21 High, 13 Medium.

## 2. Missing requirements

### R-01: Fiscal receipting is outside scope but may be unavoidable

- **Priority:** Critical
- **Finding:** PRD §3 and MVP §4 defer EFD/TRA integration, while FR-08 and FR-09 have the product issue invoices and receipts. No document says how those relate to the fiscal receipt. (Open question on legal effect; see §12 sources.)
- **Why it matters:** Tax Administration Act s.45(1) requires a supplier of goods to issue a fiscal receipt unless excluded. TRA's published threshold is TZS 11 million annual turnover. Secondary sources report that GN 352J of 2025 requires fiscal devices and billing systems to connect to TRA's EFDMS. A wholesaler could be forced to key every sale twice, or be exposed if the Business Manager printout is treated as the receipt.
- **Practical example:** A seller posts a TZS 2,400,000 sale offline and hands over the Business Manager receipt. No fiscal receipt exists.
- **Recommended resolution:** Before Milestone 2, obtain a written answer from TRA or a tax adviser: may a non-integrated system run beside an EFD/VFD? Until then: label every document as not a fiscal receipt, add a field for the fiscal receipt number and verification code on each sale, report sales that lack one, and keep an integration boundary in the architecture. Do not claim compliance.

### R-02: Tax data model is undefined

- **Priority:** High
- **Finding:** 'Tax treatment' appears in FR-08, FR-09 and AC-31 with no definition. Missing: price inclusive or exclusive of VAT, per-product category (standard, zero-rated, exempt), effective-dated rates, seller and buyer TIN/VRN, and whether the business is VAT registered.
- **Why it matters:** Posted lines are immutable, so data not captured at posting cannot be added later. The Act also has a 16% rate for certain electronically paid sales to unregistered buyers; sources disagree on whether it is operating, so rate selection may depend on buyer and payment method.
- **Practical example:** A rate changes on 1 July. A quote made on 30 June is posted on 2 July, or a June sale is returned in August.
- **Recommended resolution:** Specify configurable, effective-dated tax codes snapshotted on each line; record buyer TIN/VRN when supplied; state the rounding level (line or invoice). Seed no rate without verification. Define that returns use the original line's rate.

### R-03: No opening customer, supplier or cash balances

- **Priority:** Critical
- **Finding:** Opening stock is specified (workflow 4, AC-18). There is no equivalent for debts customers already owe, amounts owed to suppliers, unallocated advances, or cash on hand at go-live.
- **Why it matters:** A trading wholesaler cannot start from zero. Statements and debtor reports would be wrong from the first day.
- **Practical example:** A customer owes TZS 3,500,000 on paper invoices and pays TZS 1,000,000 in week one. There is nothing to allocate it to.
- **Recommended resolution:** Add controlled opening-balance events, per invoice where known, with date, reference, approver and audit, plus acceptance criteria and a reconciliation sign-off at cut-over.

### R-04: No inventory costing method

- **Priority:** Critical
- **Finding:** Purchase orders record expected cost, but no document defines unit cost, weighted average or FIFO, landed cost, cost on returns and transfers, or a price-versus-invoice difference. FR-14 has no gross margin report.
- **Why it matters:** The owner cannot tell whether a sale made a profit or what stock is worth. Cost cannot be reconstructed reliably later if receipts do not capture it.
- **Practical example:** 100 cartons bought at TZS 40,000, then 100 at TZS 46,000 plus TZS 200,000 transport. What did the next carton sold cost?
- **Recommended resolution:** Owner decides the method (weighted average is the simpler proposal, not a decision). Capture cost on every receipt and opening movement from day one, even if margin reporting is deferred. Specify treatment of late supplier invoices and of costing under out-of-order sync.

### R-05: Money and quantity rules are not specified

- **Priority:** High
- **Finding:** PRD §7 says precision and rounding must be explicit but gives none. TZS display precision, rounding point, price per piece derived from a carton price, and discount order are undefined.
- **Why it matters:** Small differences break statement and cash reconciliation.
- **Practical example:** A carton of 24 is TZS 25,000. One piece is TZS 1,041.666...
- **Recommended resolution:** Propose whole shillings on documents, higher internal precision for unit cost, one named rounding rule, and worked examples as test vectors. Each selling unit may carry its own price rather than a derived one.

### R-06: Personal data obligations are absent

- **Priority:** High
- **Finding:** The product holds customer, supplier and staff data. The documents never mention the Personal Data Protection Act.
- **Why it matters:** The Act requires controllers and processors to register with the PDPC; enforcement was announced from 9 April 2026. Transfers outside Tanzania need safeguards and, by published guidance, a permit.
- **Practical example:** Sync or cloud backup places customer names and phone numbers on a server abroad.
- **Recommended resolution:** Add a privacy requirement covering roles (customer business as controller; vendor possibly as processor), registration, minimum fields, access and correction, breach handling and transfer. Confirm with a lawyer.

### R-07: Electronic records and server location not considered

- **Priority:** High
- **Finding:** Tax Administration Act s.44(7) to (9) requires a taxable person keeping electronic documents to maintain a primary data server in Tanzania, accessible to the Commissioner General. s.44(3) sets five-year retention.
- **Why it matters:** This constrains hosting, backup and the meaning of a local-only installation, all of which Milestone 2 decides.
- **Practical example:** The team picks a free overseas cloud tier as the only server copy.
- **Recommended resolution:** Record as an architecture constraint pending legal reading of whether a shop PC qualifies. Set a minimum five-year retention with longer holds during audit, and update D-22.

### R-08: Language, date and number formats are not testable

- **Priority:** Medium
- **Finding:** D-14 is open; no format rules exist.
- **Why it matters:** Retrofitting translation is costly, and ambiguous dates cause wrong entries. Tax administration accepts Kiswahili and English (s.38).
- **Practical example:** 03/04/2027 read as March instead of April.
- **Recommended resolution:** Require externalised strings from the start, day-month-year display, comma thousands separators and East Africa Time, with a stated business-day boundary. Decide launch languages with pilot staff.

## 3. Missing wholesale workflows

### W-01: Order, dispatch and collection are collapsed into one sale

- **Priority:** High
- **Finding:** Posting a sale issues stock at once. There is no sales order, reservation, partial delivery, delivery note or paid-but-uncollected state. Delivery is deferred in PRD §3.
- **Why it matters:** Wholesale goods are often paid at one counter and released later from a store. This is an assumption to validate with the pilot.
- **Practical example:** A customer pays for 200 cartons, collects 120 today and 80 on Friday. System stock shows none of the 200, but 80 are on the floor.
- **Recommended resolution:** Ask the pilot. If it happens, add a dispatch step with release note and quantity outstanding. If not, state immediate collection as an MVP constraint.

### W-02: Void and posting mistakes have no defined path

- **Priority:** High
- **Finding:** 'Void' appears in the roles document and workflow skill but in no FR, workflow or acceptance criterion. There is also no reversal flow for a wrong receipt, payment or expense.
- **Why it matters:** Mistakes are daily events. Without a path, staff use returns or adjustments that distort reports.
- **Practical example:** TZS 500,000 is allocated to the wrong customer.
- **Recommended resolution:** Define void/reversal per document type: eligibility, reason, approver, stock and cash effect, numbering, fiscal receipt implication. Keep it distinct from a customer return.

### W-03: Batch and expiry tracking is not addressed

- **Priority:** High
- **Finding:** No document mentions batch, lot or expiry.
- **Why it matters:** It is essential for food, drink, cosmetics and medicines, and hard to add to a ledger later.
- **Practical example:** Expired cartons are sold while newer stock sits at the front.
- **Recommended resolution:** Owner names the pilot's product category. Then either include batch and expiry per movement or exclude expiry-controlled trades explicitly and keep the ledger extensible.

### W-04: Damaged, expired and written-off stock

- **Priority:** High
- **Finding:** Returns have a damaged or quarantine disposition, but there is no way out of quarantine: write-off, supplier claim, repair or markdown. FR-07 lists no damage movement.
- **Why it matters:** Damaged goods must not be sellable, and losses need to be visible.
- **Practical example:** Five broken cartons stay in quarantine for months and are counted as stock.
- **Recommended resolution:** Define stock states (sellable, damaged, quarantine, in transit), allowed transitions, approval and loss reporting.

### W-05: VAT withholding by customers or by the business

- **Priority:** Medium
- **Finding:** Payment allocation assumes a payment settles the amount paid. Tanzania has a withholding VAT scheme for appointed agents.
- **Why it matters:** An invoice may be paid short, with the difference supported by a certificate. It would show as unpaid debt.
- **Practical example:** A large institutional buyer pays an invoice less the withheld VAT.
- **Recommended resolution:** Ask whether pilot customers or the pilot are agents. If so, add a non-cash settlement type with certificate reference. Rates are reported inconsistently online, so confirm them with an adviser.

### W-06: Trade practices to validate

- **Priority:** Medium
- **Finding:** Not covered: free or bonus goods, returnable crates or deposits, assorted cartons, repacking a carton into a separate SKU, mobile-money charges, cheques and post-dated cheques. These are assumptions, not confirmed needs.
- **Why it matters:** Any one of them can break stock or cash reconciliation for a particular trade.
- **Practical example:** Buy 10 cartons, get one free: stock out is 11, revenue is 10.
- **Recommended resolution:** Use a short pilot interview checklist. Include only what the pilot actually does.

### W-07: Debt follow-up

- **Priority:** Medium
- **Finding:** Statements exist, but there is no ageing report, due date default or overdue view.
- **Why it matters:** Collecting credit is central to wholesale cash flow.
- **Practical example:** The owner cannot list debts older than 30 days.
- **Recommended resolution:** Add ageing buckets and due dates. Automatic reminders can stay deferred.

## 4. Financial and inventory risks

### F-01: Negative stock default conflicts with offline selling

- **Priority:** Critical
- **Finding:** D-04 proposes blocking negative stock. A disconnected device can only check its own copy, so two devices can each pass the check.
- **Why it matters:** Blocking cannot guarantee non-negative stock. If the server later rejects a sale whose goods have left, records no longer match reality.
- **Practical example:** Ten cartons in stock; two counters each sell eight offline.
- **Recommended resolution:** State that block applies to locally known stock, and that a completed physical sale is always accepted at sync, then flagged as a shortage for resolution. Alternative: give one device authority over each stock location. Amend D-04, D-05 and AC-25 together.

### F-02: Payments, returns and credit can be over-applied across devices

- **Priority:** High
- **Finding:** Conflict handling is written around stock. The same invoice can be paid twice, the same line returned twice, or a credit limit exceeded, on separate offline devices.
- **Why it matters:** These cause real money loss or double refunds.
- **Practical example:** Two branches each refund the same returned carton.
- **Recommended resolution:** Add these to workflow 12 and acceptance criteria. Proposal: cash refunds only on the device or branch holding the original sale unless online; excess payment becomes visible unallocated credit.

### F-03: Duplicate submission is only half covered

- **Priority:** High
- **Finding:** Event IDs stop the same event being delivered twice. They do not stop a person entering the same payment or supplier invoice twice as two events.
- **Why it matters:** Balances are silently wrong.
- **Practical example:** Two staff record the same mobile-money message.
- **Recommended resolution:** Warn or block on repeated payment method plus reference, and supplier plus invoice number, with an audited override.

### F-04: Cash control omits non-cash methods and custody

- **Priority:** High
- **Finding:** 'Register' and 'method' are mentioned, but not how bank and mobile-money balances are confirmed, who owns a shift, whether two users share a drawer, or whether counting is blind.
- **Why it matters:** Shortages cannot be attributed.
- **Practical example:** Three sellers use one drawer and it is TZS 50,000 short.
- **Recommended resolution:** One open shift per drawer with a named custodian, handover event, separate confirmation list for mobile-money and bank references, and owner choice on blind count.

### F-05: Stock count during trading

- **Priority:** Medium
- **Finding:** Workflow 4 mentions a cut-off but not how later or late-syncing movements are treated.
- **Why it matters:** Variance can be invented or hidden.
- **Practical example:** A sale made offline before the count arrives after approval.
- **Recommended resolution:** Compare against movements up to the count time, keep provisional until all devices for that location have synced, or freeze the location.

### F-06: Profit and accounting basis remain open

- **Priority:** Medium
- **Finding:** D-11 defers a general ledger, which is reasonable, but reports have no stated basis.
- **Why it matters:** Users will read cash received as profit.
- **Practical example:** A credit-heavy month looks poor in cash and strong in sales.
- **Recommended resolution:** Label each report cash or accrual. Do not offer a net profit figure until costing and expenses support it.

## 5. Offline-first risks

### O-01: Several computers in one shop without internet is undefined

- **Priority:** Critical
- **Finding:** Offline is described per device and sync goes through a server. Nothing says whether two counters on one local network share live data.
- **Why it matters:** This decides the whole architecture. Internet loss would otherwise split one shop into separate stock and cash books.
- **Practical example:** Cashier cannot see the invoice the salesperson posted two metres away.
- **Recommended resolution:** Owner chooses for the pilot: one PC only; one local host PC with others on the LAN; or independent devices with cloud sync. Make this a blocking decision ahead of D-05 and D-07.

### O-02: Pilot gates require sync that may not exist

- **Priority:** Critical
- **Finding:** D-07 allows a single-device local pilot, yet FR-17 and release gate 11 require interrupted sync and duplicate delivery tests, and MVP §2 requires visible sync state.
- **Why it matters:** The gates cannot be passed or are passed trivially, and scope and cost stay unknown.
- **Practical example:** A one-PC pilot has no server to acknowledge AC-59.
- **Recommended resolution:** Split gates into local-pilot and sync-release sets. Keep event IDs and an outbox from the first build either way.

### O-03: Backup policy does not protect against device loss

- **Priority:** Critical
- **Finding:** D-16 proposes local backup or export for the prototype. There are no recovery targets, frequency, off-device copy, encryption or restore drill interval. A real pilot holds real records before 'production'.
- **Why it matters:** For a single PC, theft, disk failure or ransomware can lose everything, including debts.
- **Practical example:** The backup is on the same disk as the database.
- **Recommended resolution:** Require automatic daily backup to a second medium before any pilot with real data, a stated maximum data loss, encrypted files, a tested restore, and a visible warning when a backup is overdue.

### O-04: Restore and reinstall can duplicate or reuse identities

- **Priority:** High
- **Finding:** 'Restore after some events synchronized' is listed with no rule.
- **Why it matters:** A restored device can reissue document numbers or resend events.
- **Practical example:** Yesterday's backup is restored; invoice 0153 is issued again.
- **Recommended resolution:** A restore creates a new device identity or sequence epoch; numbering never reuses; reconcile with server history. Add an acceptance criterion.

### O-05: Document numbering is open but blocks sales

- **Priority:** High
- **Finding:** D-03 is Open; FR-09 requires a unique reference.
- **Why it matters:** It cannot be changed safely after documents are issued.
- **Practical example:** Two offline devices both print INV-101.
- **Recommended resolution:** Decide before Milestone 2. A device-prefixed sequence is the simplest proposal; check any fiscal numbering rule under R-01.

### O-06: Offline login, disabled users and stolen devices

- **Priority:** High
- **Finding:** Workflow and roles documents defer the cache policy. Local data encryption and failed-login limits are not required.
- **Why it matters:** A dismissed employee or thief can keep using an offline PC.
- **Practical example:** A stolen laptop holds the full customer ledger.
- **Recommended resolution:** Require per-user credentials, lock on idle, encrypted local data, owner recovery method, and a stated maximum offline age for permissions, with the residual risk disclosed.

### O-07: Device clock and power failure

- **Priority:** Medium
- **Finding:** Clock drift is listed without a rule; power cuts are covered only as 'atomically'.
- **Why it matters:** Wrong dates affect tax periods, licence expiry and reports.
- **Practical example:** A PC resets to 2020 after a flat CMOS battery.
- **Recommended resolution:** Record device and server times, warn when time moves backwards, and test forced power-off during posting and backup.

## 6. Multi-branch considerations

### B-01: Branch, warehouse and register relationship is undefined

- **Priority:** High
- **Finding:** FR-02 says branches and warehouses exist, not whether a warehouse belongs to one branch or serves several.
- **Why it matters:** Permissions, stock availability and reports depend on it.
- **Practical example:** A central store supplies two shops; which manager approves its count?
- **Recommended resolution:** Define the hierarchy: business, branch, location, register; state whether a location may be shared.

### B-02: Customer account ownership across branches

- **Priority:** High
- **Finding:** Nothing says whether customers, balances, prices and credit limits are business-wide or per branch, or whether branch B can accept payment for branch A.
- **Why it matters:** This also tensions with AC-04, which hides Branch-A data from Branch-B.
- **Practical example:** A customer pays in Arusha for goods bought in Dar es Salaam.
- **Recommended resolution:** Proposal for decision: one business-wide customer record; branch staff see balance and open invoice references needed to collect, not full history; cash stays with the receiving register.

### B-03: Transfers need exception rules

- **Priority:** Medium
- **Finding:** Dispatch and receipt are linked, but cancellation, rejection, loss in transit, cost carried and who may receive are unspecified.
- **Why it matters:** Stock can stay in transit indefinitely.
- **Practical example:** 40 cartons sent, 37 arrive.
- **Recommended resolution:** Define states, separate send and receive permissions, ageing alerts and loss approval. Defer if the pilot has one branch.

## 7. User roles and permission gaps

### P-01: Catalogue misses actions the workflows need

- **Priority:** High
- **Finding:** No permission for: void or reversal; opening balances; backup and restore; price override (as distinct from discount); sale below cost or minimum; credit-limit override; over-return exception (AC-37); shift handover; transfer dispatch versus receive; supplier return; write-off; data import.
- **Why it matters:** Unlisted actions tend to end up open to everyone or owner-only by accident.
- **Practical example:** Anyone able to restore a backup can roll back the day's cash sales.
- **Recommended resolution:** Add each action and publish a role-by-permission matrix with default grants.

### P-02: Field visibility and delegation limits

- **Priority:** High
- **Finding:** Nothing restricts who sees cost, margin or supplier prices, or stops an administrator granting permissions they do not hold.
- **Why it matters:** Sensitive commercial data leaks, or delegation becomes escalation. AC-02 covers only owner elevation.
- **Practical example:** An administrator gives a friend refund approval.
- **Recommended resolution:** Add cost/margin view permission and a rule that no user grants beyond their own authority.

### P-03: Separation of duties is optional with no default

- **Priority:** Medium
- **Finding:** Roles §5 says 'where configured'. Small shops may have one or two people.
- **Why it matters:** Fraud controls may be silently off, or approvals may block trading offline.
- **Practical example:** Manager is absent and a refund needs approval.
- **Recommended resolution:** Ship safe defaults, allow an explicit audited owner exception, and support in-person approval with the approver's own credential.

### P-04: Vendor licence actions and recovery boundary

- **Priority:** Medium
- **Finding:** Vendor suspension effects on an active business, and vendor help with a forgotten owner password, are undefined.
- **Why it matters:** A recovery back door would break the privacy boundary; no recovery would lose access.
- **Practical example:** The only owner forgets the password.
- **Recommended resolution:** Define a customer-held recovery code. State exactly which functions stay available when a licence lapses: at minimum reading and export; owner decides on posting.

## 8. MVP scope recommendations

### M-01: MVP is too broad to validate at once

- **Priority:** Critical
- **Finding:** MVP §2 requires nearly the whole PRD while pilot branch and device counts are open. This conflicts with minimal budget.
- **Why it matters:** A long build delays the first real feedback.
- **Practical example:** Transfers, multi-device sync and purchase orders are built before one sale is piloted.
- **Recommended resolution:** Proposed increments, for owner decision: (1) one business, one branch, one host PC: users, products, units, opening balances, receipts with cost, sales, credit and payments, returns and void, cash close, audit, backup/restore; (2) suppliers, purchase orders, fuller reports; (3) sync, second branch, transfers. Model business and branch IDs from the start.

### M-02: Defer until a pilot asks

- **Priority:** Medium
- **Finding:** Customer-specific price lists, configurable role editor, hardware-specific printing, cash drawer, in-app support sessions, and a full licence limits engine.
- **Why it matters:** Each adds tests and cost without proving the core workflow.
- **Practical example:** Building remote support sessions before there is a second customer.
- **Recommended resolution:** Keep quantity tiers, fixed role bundles, Windows printing and manual consented support. Keep minimal licence issue and activation.

### M-03: Getting existing data in

- **Priority:** High
- **Finding:** No product, customer or balance import is specified.
- **Why it matters:** Typing a few thousand products by hand can stop adoption.
- **Practical example:** The pilot keeps its catalogue in Excel.
- **Recommended resolution:** Add CSV import with preview, validation and no partial commit, for products and opening balances.

## 9. Acceptance-criteria weaknesses

### A-01: Criteria defer to rules that do not exist

- **Priority:** High
- **Finding:** AC-14 'defined precision', AC-16 'documented threshold/rule', AC-25 and AC-32 'approved policy', AC-35 'approved treatment', AC-54 'as required'.
- **Why it matters:** A tester cannot decide pass or fail.
- **Practical example:** Two quantity-tier interpretations both satisfy AC-16.
- **Recommended resolution:** Resolve the decision, then rewrite as given/when/then with numbers. Example: a tier from 10 cartons applies at 10, not at 9; state whether it prices all units or only those above.

### A-02: Workflows without criteria

- **Priority:** High
- **Finding:** No criterion for: supplier returns and credit notes, supplier overpayment, expense approval, owner drawings, backup overdue, restore identity, offline permission expiry, document number uniqueness across devices, or cost. AC-69 asks for mapping but no matrix exists.
- **Why it matters:** Features can be declared complete while untested.
- **Practical example:** FR-12 includes supplier returns; AC-41 to AC-45 do not test them.
- **Recommended resolution:** Add a table of FR to workflow to AC to permission and fill gaps.

### A-03: No measurable non-functional targets

- **Priority:** Medium
- **Finding:** No data volume, speed, offline duration, supported Windows version or recovery target.
- **Why it matters:** 'Reliable' cannot be verified on modest hardware.
- **Practical example:** Sale search takes eight seconds with 50,000 lines.
- **Recommended resolution:** Set targets with the owner from pilot figures, then test on the lowest supported PC.

### A-04: Over-return exception is contradictory

- **Priority:** Medium
- **Finding:** Workflow 7 validates remaining eligible quantity; AC-37 allows a privileged exception that has no permission or accounting rule.
- **Why it matters:** It permits refunds for goods never sold.
- **Practical example:** Return of 12 against a sale of 10.
- **Recommended resolution:** Remove the exception, or handle goods without a matching sale as a separate audited flow.

## 10. Questions requiring a decision from ChatGPT

ChatGPT can settle specification wording. Items marked Owner or Adviser must not be decided by either assistant.

| No. | Question | Decided by | Blocks |
|---|---|---|---|
| Q1 | Can a non-integrated system run beside an EFD/VFD, and what must its printouts say? | Adviser, then Owner | R-01 |
| Q2 | Pilot topology: one PC, LAN host, or synced devices? | Owner | O-01, O-02 |
| Q3 | Is the first pilot one branch? | Owner | M-01, B-01 |
| Q4 | Which trade and product category is the pilot? Is expiry tracking needed? | Owner | W-03, W-06 |
| Q5 | Do goods leave at the time of sale, or later from a store? | Owner (pilot interview) | W-01 |
| Q6 | Weighted average or FIFO? | Owner, with accountant | R-04 |
| Q7 | Accept completed offline sales that cause shortages? | ChatGPT proposes, Owner approves | F-01 |
| Q8 | Are customer accounts and credit limits business-wide? | Owner | B-02 |
| Q9 | What may a business do when its licence lapses? | Owner | P-04 |
| Q10 | Is the pilot or its main customers VAT registered or withholding agents? | Owner | R-02, W-05 |
| Q11 | Where may server copies and backups be hosted? | Adviser, then Owner | R-06, R-07 |
| Q12 | Which document-numbering scheme? | ChatGPT proposes, Owner approves | O-05 |
| Q13 | English only, or English and Kiswahili, at pilot? | Owner | R-08 |

## 11. Prioritized list of corrections

### Critical

1. R-01: Fiscal receipting is outside scope but may be unavoidable
2. R-03: No opening customer, supplier or cash balances
3. R-04: No inventory costing method
4. F-01: Negative stock default conflicts with offline selling
5. O-01: Several computers in one shop without internet is undefined
6. O-02: Pilot gates require sync that may not exist
7. O-03: Backup policy does not protect against device loss
8. M-01: MVP is too broad to validate at once

### High

9. R-02: Tax data model is undefined
10. R-05: Money and quantity rules are not specified
11. R-06: Personal data obligations are absent
12. R-07: Electronic records and server location not considered
13. W-01: Order, dispatch and collection are collapsed into one sale
14. W-02: Void and posting mistakes have no defined path
15. W-03: Batch and expiry tracking is not addressed
16. W-04: Damaged, expired and written-off stock
17. F-02: Payments, returns and credit can be over-applied across devices
18. F-03: Duplicate submission is only half covered
19. F-04: Cash control omits non-cash methods and custody
20. O-04: Restore and reinstall can duplicate or reuse identities
21. O-05: Document numbering is open but blocks sales
22. O-06: Offline login, disabled users and stolen devices
23. B-01: Branch, warehouse and register relationship is undefined
24. B-02: Customer account ownership across branches
25. P-01: Catalogue misses actions the workflows need
26. P-02: Field visibility and delegation limits
27. M-03: Getting existing data in
28. A-01: Criteria defer to rules that do not exist
29. A-02: Workflows without criteria

### Medium

30. R-08: Language, date and number formats are not testable
31. W-05: VAT withholding by customers or by the business
32. W-06: Trade practices to validate
33. W-07: Debt follow-up
34. F-05: Stock count during trading
35. F-06: Profit and accounting basis remain open
36. O-07: Device clock and power failure
37. B-03: Transfers need exception rules
38. P-03: Separation of duties is optional with no default
39. P-04: Vendor licence actions and recovery boundary
40. M-02: Defer until a pilot asks
41. A-03: No measurable non-functional targets
42. A-04: Over-return exception is contradictory

## 12. Regulatory evidence and confidence

Checked 28 December 2026. Verify again before relying on any item.

| Point | Evidence level | Source |
|---|---|---|
| Fiscal receipt duty (s.45), primary data server (s.44(7)-(9)), five-year retention (s.44(3)), official languages (s.38) | Official consolidated text, Tax Administration Act Cap. 438 | [OCPD](https://www.ocpd.go.tz/uploads/documents/sw-1788256265-CHAPTER%20438-THE%20TAX%20ADMINISTRATION%20ACT%20ANNUAL%20SUPPLEMENT%202025%20CHAPA%20DOM.pdf) |
| TZS 11 million fiscal device threshold | Official TRA page; page may lag amendments | [TRA](https://www.tra.go.tz/page/efd-vfd-suppliers) |
| Billing systems must connect to EFDMS (GN 352J of 2025) | Secondary source only; gazette text not read | [Zatra](https://www.zatra.co/post/efd-receipt-verification-tanzania) |
| VAT registration threshold TZS 200 million (Mainland), standard rate 18% | Secondary sources | [Auditax](https://auditaxinternational.co.tz/value-added-tax-vat/) |
| 16% rate for certain electronically paid sales to unregistered buyers | In Finance Act 2025; commencement reported inconsistently | [PwC](https://taxsummaries.pwc.com/tanzania/corporate/other-taxes) |
| Domestic pricing and payment in TZS (GN 198 of 2025), subject to exceptions | Copy of Bank of Tanzania public notice on a third-party site | [Notice](https://tansaania.info/wp-content/uploads/2025/05/Tansaania-Panga-avalik-teade.pdf) |
| PDPC registration and enforcement date | National press | [Daily News](https://dailynews.co.tz/pdpc-issues-final-reminder-for-data-registration/) |
| Withholding VAT scheme for appointed agents (W-05); rates not relied on | Secondary source | [Legal500](https://www.legal500.com/intelligence/tanzania/tax/tanzania-finance-act-2026-key-tax-changes-foreign-investors-must-know) |
| Permit for transfers outside Tanzania | Law firm guidance | [DLA Piper](https://dlapiperdataprotection.com/?c=TZ&t=law) |

The TZS rule supports D-01 as TZS-only for domestic MVP transactions; importers' foreign-currency supplier invoices should be confirmed as a possible exception.

Not verified: Zanzibar requirements (treated as out of scope; ZRA runs a separate fiscal system), sector licences, and weights and measures rules. All statements about how wholesalers trade are assumptions until a pilot confirms them.
