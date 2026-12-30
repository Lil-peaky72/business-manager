# Business Manager — Product Requirements

**Status:** Owner-approved requirements baseline; Milestone 1 closed 2026-12-28  
**Initial market:** Tanzania | **Initial segment:** Wholesale | **Platform:** Windows desktop

## 1. Purpose and principles
Business Manager is an offline-first operations system for independent businesses. The initial product supports wholesale trading through coherent inventory, sales, customer credit, purchasing, supplier balances, cash control and reporting.

- Offline operation is for daily business; internet is for synchronization, owner visibility, backup, licensing and updates.
- Local approved operations must not wait for a live server.
- The customer owner controls the business, branches, staff, permissions, devices and records.
- The vendor sells/supports the software and controls licences; it is not the customer's business operator and has no routine access to private business records.
- Posted sales, payments, stock movements and financial events are immutable. Corrections use linked reversals, returns, refunds or adjustments.
- Customers retain data ownership and export capability regardless of licence status.
- Prefer a small, understandable product; never invent data or claim unverified legal compliance.

## 2. Users and context
Business owner, business administrator, branch manager, salesperson, cashier, stock controller, purchasing officer, finance officer and read-only auditor. Vendor support and vendor licence administrator are separate vendor-side roles, not customer staff.

Desktop-first Windows experience; keyboard/mouse workflows, clear business/branch context, dense operational records, readable large amounts and Windows scaling are important. Initial copy is proposed English-first with localization readiness; Kiswahili launch scope remains open.

## 3. Product boundary
**In scope:** business setup; branches/warehouses; users and permissions; product catalogue; units/conversions; wholesale prices and quantity breaks; inventory receipts/transfers/counts/adjustments; customers; sales and transaction documents; credit and payment allocation; returns/refunds; suppliers/purchasing; supplier balances/payments; cash/expenses; operational reports; audit history; offline persistence/sync status; backup/export; business-level licensing.

**Not assumed for MVP:** payroll; full statutory accounting/GL; external regulatory filings or government-system integrations; bank/mobile-money gateway integrations; customer/supplier portals; ecommerce/delivery; manufacturing; advanced warehouse automation; multi-currency accounting; AI forecasting; vendor access to customer records. These require separate approval.

## 4. Functional requirements
- **FR-01 Business identity:** owner creates business profile, contact details, base currency, locale/time zone and configured settings.
- **FR-02 Organization:** owner creates branches and warehouses; records and staff access are scoped to business and location.
- **FR-03 Access:** named users, roles and explicit permissions; enforce authorization on data operations, not only UI controls.
- **FR-04 Products:** stable SKU, name, category, optional description, active status, stock policy and applicable units.
- **FR-05 Units:** base unit plus approved purchase/selling units and conversion factors; historical transactions retain original unit/factor context.
- **FR-06 Pricing:** default wholesale price and optional quantity breaks; applied price/discount is snapshotted on posted lines.
- **FR-07 Inventory:** append-only movement ledger for opening stock, receipt, sale, transfer, return, count and adjustment; stock views derive from movements.
- **FR-08 Sales:** draft and post sales with seller, branch, customer, items, quantities, prices, discounts, tax treatment, payment status and references.
- **FR-09 Documents:** durable invoice/receipt with unique reference, business/customer details, line details, totals, tax treatment, payment details and date/time.
- **FR-10 Customer credit:** track unpaid/part-paid/paid balances; record payments and allocations; produce reconcilable statements.
- **FR-11 Returns:** link return to original sale; capture quantity, reason and disposition; create stock and financial effects as separate traceable events.
- **FR-12 Purchasing:** purchase orders, partial receipts, supplier invoices, returns/credit notes and partial payments; ordered/received/invoiced/paid remain distinct.
- **FR-13 Cash:** opening, receipts, outflows, expenses, transfers/drops, close and variance review by register/payment method.
- **FR-14 Reports:** sales, stock, debtors, creditors, purchases, expenses and cash; scope, period, currency, filters, generation time and sync context shown.
- **FR-15 Audit:** sensitive actions capture actor, action, entity, timestamp, device/context, reason and relevant before/after values.
- **FR-16 Offline:** approved local operation is committed atomically before network activity; failed sync never deletes local records.
- **FR-17 Sync:** durable outbox/inbox, stable event IDs, idempotency, safe retries and explicit conflict resolution; no last-write-wins for posted financial/stock events.
- **FR-18 Recovery:** verified backup/restore and customer export, including after licence expiry or revocation.
- **FR-19 Licensing:** manually issued and vendor-controlled business licence, online activation, approved limits/modules; exact limits and offline grace policy remain open.
- **FR-20 Support boundary:** vendor data access is off by default; exceptional support access is customer-authorized, scoped, time-limited and audited.

## 5. Non-functional requirements
**Reliability:** local commits survive restart/power interruption; retries are safe; duplicate delivery cannot duplicate transactions.  
**Integrity:** posted records immutable; stock ledger append-only; posted money uses integer minor units or rigorously defined decimal arithmetic, never binary floating point; quantity precision explicit.  
**Security:** tenant and branch isolation, least privilege, secure credentials, audited sensitive actions, secrets excluded from source/logs.  
**Privacy:** no routine vendor access to customer operational records.  
**Usability:** visible offline/pending/syncing/synced/failed/conflict states; accessible keyboard focus; preserved form input; confirmation for consequential actions.  
**Maintainability:** domain logic separated from UI/infrastructure; avoid unnecessary dependencies and paid services.

## 6. Navigation and screen structure
**Superseded on 2026-12-29.** The owner supplied the application layout, which has ten sidebar pages. The current structure is in [APP_LAYOUT.md](APP_LAYOUT.md). The list below stays as the record of the required scope: its workflows are still required, including Purchasing & Suppliers and Cash & Expenses, which have no page in the new layout yet.

The primary navigation was grouped into seven modules, in this order:

1. **Dashboard** — business overview, daily activity and operational alerts.
2. **Business Administration** — business setup, branches, employees and roles, devices, synchronization, backups, licensing and application settings.
3. **Products & Inventory** — product catalogue, units, prices, stock ledger, counts, adjustments and warehouses.
4. **Sales & Customers** — sales workspace, new sale/checkout, sales history, customer accounts, credit, payments, returns and refunds.
5. **Purchasing & Suppliers** — supplier directory, purchase orders, goods receiving and supplier balances.
6. **Cash & Expenses** — payment records, cash registers, closing/reconciliation and expenses.
7. **Reports & Audit** — operational reports, exports and audit history.

Sign-in is an entry flow, not a primary navigation module. The existing individual screens remain available as nested pages, tabs or actions within these modules; grouping is not permission to remove required workflows. Navigation may be permission-aware, but backend/local authorization remains mandatory.

## 7. Data conventions
TZS and Africa/Dar_es_Salaam are proposed defaults, not universal hard-coded assumptions. Currency, time zone, quantity precision, unit conversions, tax treatment and rounding must be explicit. Do not invent tax rates or make unverified legal or compliance claims. Distinguish actual, pending, estimated, forecast and demo data.

## 8. Technical boundary
This is a product specification, not a final architecture. Tauri, SQLite, PostgreSQL, API framework, sync transport, hosting, backup provider and signing approach are Milestone 2 decisions. No paid service is approved here.

## 9. Approval
Milestone 1 is accepted only after Claude's review is reconciled, critical/high findings are resolved or accepted as risks, blocking decisions are addressed, all companion documents agree and the owner approves Milestone 2.