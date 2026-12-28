# Business Manager — Wholesale Workflows

**Status:** Owner-approved workflow baseline; Milestone 1 closed 2026-12-28.

## Workflow rules
Drafts may be edited by authorized users. Posted events are immutable. Corrections use linked reversals, returns, refunds, credit notes or adjustments. Local commit precedes synchronization. Every event identifies business, branch/location, actor, device and time.

## 1. Business setup
Owner creates business identity and owner account; configures currency/locale/time zone and contact details; creates initial branch and warehouse; creates named staff accounts and assigns role/scope; registers products and units; records opening stock through controlled opening-balance events; reviews setup. Critical settings require owner/delegated permission and audit.

## 2. Branches and warehouses
Owner creates branches and warehouses, assigns staff and defines consolidated versus branch-only visibility. A transfer records source, destination, items, units and reason. Dispatch and receipt are linked events; partial receipt, discrepancy, damage and in-transit stock remain visible. A branch belongs to the customer business, not the vendor.

## 3. Product, units and pricing
Authorized user creates SKU, name, category and base stock unit. Permitted selling/purchasing units and conversion factors are configured (e.g. carton to pieces). Default wholesale price and quantity breaks are configured. Each transaction snapshots the unit, conversion context and applied price. Later master-data changes do not rewrite historical documents or stock.

## 4. Inventory receipt and stock control
**Goods receipt:** select purchase order/direct authorized receipt; record supplier, destination, items, ordered and received quantities; record short/over/damaged goods; post receipt to create movements; match supplier invoice separately.  
**Opening stock:** capture product, location, quantity, unit, valuation/source note and responsible actor; approve where required; post opening movements.  
**Count/adjustment:** open scoped count; capture counted quantity and cut-off; compare to expected; review variance/reason; approve and post adjustment movement.  
Stock-on-hand derives from movement history. Negative stock and concurrent offline sales follow explicit policy, never silent overwrite.

## 5. Wholesale sale
Seller selects branch, customer or approved walk-in account; adds items/quantities/units; system resolves price tier and displays discounts/tax treatment; checks availability under approved stock policy; records cash/part-payment/credit; validates permissions and required fields; posts immutable sale and stock issue atomically or through recoverable local transaction; records payment allocation; generates local invoice/receipt; queues sync without blocking. Duplicate submit/retry must not create duplicate sale.

## 6. Customer credit and payments
Owner configures credit eligibility/terms if enabled. Credit/part-paid sale creates receivable linked to invoice. Cashier records payment method/reference/amount and allocates it to eligible invoices. Unallocated amounts and overpayments remain explicit. Statement reconciles invoices, payments, credit notes and running balance. Credit limits, due dates and approval policy are decision items.

## 7. Returns and refunds
Authorized user selects original sale/lines; records return quantity, reason, condition and disposition (restock/damaged/quarantine); validates remaining eligible quantity; obtains required approval; posts linked return and stock movement; issues refund, customer credit or credit note as a separate financial event. Original sale remains unchanged.

## 8. Purchasing and suppliers
Purchasing user creates order with supplier, items, quantities, expected costs and destination. Goods receipt records actual full/partial delivery and discrepancies. Supplier invoice is matched separately. Supplier payment supports partial allocation. Supplier statement reconciles invoices, credit notes and payments. Supplier return is a separate linked event. Purchase order is not proof that goods arrived or money was paid.

## 9. Cash and expenses
Cashier opens register/shift with opening amount; receipts and outflows are recorded by method and source; expenses, supplier payments, refunds, cash drops/transfers and owner drawings remain distinct. At close, expected and counted amounts are compared by method/register. Variance requires explanation and approval per policy. Close is immutable; correction is an adjustment event.

## 10. Reports and audit
User selects report, business/branch scope, date range and filters. Report displays currency, generation time and sync status. Totals drill down to source records. Owner reviews sales, stock, receivables, payables, expenses and cash variances. Sensitive changes are traceable in audit history.

## 11. Offline and sync cases
**Offline sale:** local data and permission snapshot are available; sale commits atomically; UI says saved locally/pending sync; outbox sends stable event ID on reconnect; server durably accepts; client marks synced.  
**Failed sync:** local record/outbox remains; UI explains failure; retry uses same identity; duplicate delivery is idempotent.  
**Concurrent offline stock:** server detects incompatible events/oversell; conflict shows affected documents and quantities; owner-authorized resolution uses allocation, backorder, reversal or adjustment; original histories remain.  
**Device loss:** restore from verified backup/sync history. Unsynchronized local-only data can be lost if device is destroyed before backup; disclose and mitigate through backup policy.

## 12. Exceptional scenarios requiring policy
Negative stock; concurrent offline sale; offline invoice-number collision; partial/damaged receipt; supplier invoice mismatch; customer overpayment/unallocated cash; non-restockable return; duplicate payment/return; cash variance; device clock drift; offline branch transfer; user disabled while device offline; licence expiry offline; restore after some events synchronized; conversion change with existing stock; tax rule change between quote and invoice. Each must have a defined rule before implementation.