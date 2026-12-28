---
name: business-management-workflows
description: Model practical small-business operations and controls for Business Manager, including sales, inventory, purchasing, cash, accounting, staff, branches, and auditability.
---

# Business Management Workflows

Use when defining domain behavior, database models, permissions, reports, business rules, or user journeys.

## Product boundaries
- Customer business owner controls their business, branches, users, roles, devices, records, and operational decisions.
- Business Manager vendor issues and controls software licences and provides support; it does not operate customer businesses or routinely access private business records.
- A business licence covers the customer business and permitted branches/devices/modules. Branches report to their own business owner.
- Offline-first: local operations continue offline; internet enables synchronization, remote visibility, backups, licensing activation/validation, and updates.
- Core sales and stock recording must not depend on a live network response.

## Sales cycle
Quote/order where applicable -> sale -> payment allocation -> receipt -> stock issue -> cash/settlement reconciliation -> reporting.
- Record seller, device, branch, customer where relevant, items, quantities, prices, discounts, tax treatment, totals, payment method, timestamps, and status.
- Distinguish unpaid, part-paid, paid, voided, refunded, and reversed states.
- A posted sale is immutable. Correct it with a reversal, return, refund, or adjustment event; preserve the original.

## Inventory cycle
Product setup -> opening balance -> purchase/receipt -> transfer -> sale/issue -> return/adjustment -> stock count -> reconciliation.
- Maintain an append-only stock movement ledger with source references, location, quantity, unit, reason, actor, and timestamp.
- Derive stock on hand from movements; do not silently overwrite history.
- Detect negative stock and concurrent offline sales against limited stock; apply an explicit policy.
- Track reserved, available, damaged, and in-transit quantities only when required.

## Purchasing and suppliers
Purchase request/order -> supplier confirmation -> goods receipt -> supplier invoice -> payment -> supplier balance reconciliation.
- Distinguish ordered, received, invoiced, and paid quantities/amounts.
- Support partial receipts and partial payments.
- Link received stock to purchase and supplier documents.
- Record supplier returns and credit notes as traceable events.

## Cash and expenses
Cash opening -> receipts/payments -> cash drops/transfers -> expense recording -> shift/day close -> variance review.
- Reconcile expected cash with counted cash by payment method and register/device.
- Record who opened/closed a shift and who approved adjustments.
- Keep expenses distinct from owner drawings, transfers, supplier payments, and asset purchases.
- Require evidence or notes for material adjustments where configured.

## Accounting and reporting
- Use double-entry accounting if a general ledger is implemented; each posted journal must balance.
- Define a chart of accounts and account mappings before generating financial statements.
- Keep source documents linked to ledger entries.
- Distinguish cash basis from accrual basis reporting; do not mix silently.
- Profit is not cash received. Correctly treat inventory purchases, receivables, payables, tax, capital expenditure, and owner withdrawals.
- Store money in integer minor units or a rigorously defined decimal type; never use binary floating point for posted money.
- Every report defines period, branch/business scope, currency, accounting basis, filters, and generation time.
- Show drill-down from totals to source transactions and distinguish actual, estimated, forecast, and demo data.

## Staff and permissions
- Use role-based permissions scoped to business and, where appropriate, branch.
- Apply least privilege; separate recording, approving, refunding, voiding, stock adjustment, payroll, and user administration.
- Sensitive actions capture actor, time, reason, and approval where required.
- A cashier account is not a business-owner account.

## Offline-first data and synchronization
- Save each local transaction atomically before network synchronization.
- Assign stable unique event IDs and record business, branch, user, device, local timestamp, and schema version.
- Use an outbox for outgoing events and inbox/idempotency keys for received events.
- Retry safely; duplicate delivery must not duplicate a sale, payment, stock movement, or journal.
- Preserve ordering where domain rules require it; do not assume device clocks are perfectly synchronized.
- Detect conflicts explicitly. Never use last-write-wins for money, posted sales, stock movements, or accounting journals.
- Do not delete local records after upload failure. Acknowledge sync only after durable server acceptance.
- Maintain auditable sync status and recovery.

## Audit, privacy, and security
- Tenant isolation is mandatory: every business-owned record is scoped to the correct business.
- Branch access is scoped and enforced by server and local application.
- Audit actor, action, entity, timestamp, device, reason, and relevant before/after values for sensitive changes.
- Keep customer business data private from the vendor by default; support access is time-limited, customer-authorized, and audited.
- Backups must be restorable and tested. Export remains possible if a licence expires or is revoked.
- Licence failure must never erase data or unexpectedly stop already-authorized local work.

## Implementation discipline
- Map the real workflow before adding screens or tables.
- Prefer one source of truth for each business fact.
- Model events and state transitions explicitly.
- Test partial payments, returns, reversals, offline retries, duplicate sync, branch isolation, and concurrent stock changes.
- Treat ERPNext and Odoo documentation as workflow references, not permission to copy their code, branding, or licensed assets.
