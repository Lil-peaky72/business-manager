# Business Manager — MVP Scope

**Status:** Owner-approved MVP planning baseline; Milestone 1 closed 2026-12-28. Individual scope choices marked open remain subject to the decision register.

## 1. MVP objective
Deliver a dependable local-first wholesale operations product suitable for a real pilot. It is not a complete ERP. Ordinary local operations must continue without internet.

## 2. Required MVP capabilities
**Foundation:** business profile/owner; branch and warehouse structure; named local users and baseline roles; Windows desktop shell and durable local database; backup/export and recovery path; visible offline/sync state.  
**Products/inventory:** catalogue, categories, SKU, base and alternative units/conversions, basic wholesale prices/quantity breaks, opening stock, receipts, movement history, counts/adjustments and stock by location.  
**Sales/customers:** customer records, draft/post sale, cash/part-paid/credit status, transaction document, payment recording/allocation, customer balance/statement, traceable return/refund/credit note.  
**Purchasing/suppliers:** supplier records, purchase orders, partial goods receipts, supplier invoice/balance, partial payments; supplier return/credit note included if validated by pilot, otherwise explicitly deferred.  
**Cash/reporting:** register open/close, receipts/outflows, basic expenses, variance visibility/approval, sales/stock/debtors/creditors/purchases/cash reports and sensitive-action audit.  
**Safety:** permission enforcement, immutable posted records, offline local save, safe restart, duplicate prevention, customer export independent of licence status.

## 3. Conditional MVP decisions
- One active pilot branch or multiple active branches.
- Single-device pilot, multiple independent devices, or coordinated devices on a local network.
- Opening-balance/import scope for existing customer debts, supplier debts and cash balances.
- Customer-specific price lists.
- Credit limits, due dates and mandatory approvals.
- Negative-stock policy.
- Barcode scanner/printer/cash drawer integrations.
- English-only launch or English and Kiswahili.
- Tax configuration depth and required transaction-document content.
- Inventory costing method for stock valuation and cost-based reports.
- Supplier returns in first pilot.
- Full double-entry general ledger versus operational cash/receivable/payable controls.
- Cloud backup provider and hosting budget.

## 4. Explicitly deferred unless approved
Payroll/HR; full GL and statutory statements; external regulatory filings and government-system integrations; bank/mobile-money/payment gateways; customer/supplier portals; ecommerce/delivery; manufacturing; advanced analytics/AI forecasting; multi-currency accounting; RFID/warehouse automation; vendor-side access to private customer records.

## 5. Pilot release gates
1. Owner sets up business, branch, warehouse and staff.
2. Product units/conversions/pricing behave consistently.
3. Stock reconciles to traceable movement history.
4. Seller completes offline sale and retrieves the transaction document after restart.
5. Cash, part-payment and credit reconcile.
6. Customer payments/statements reconcile to invoices.
7. Returns/refunds preserve original sale and create correct linked events.
8. Purchasing distinguishes ordered/received/invoiced/paid.
9. Cash close displays expected versus counted and preserves variance.
10. Unauthorized roles/branches cannot access restricted actions/data.
11. Restart, interrupted sync and duplicate delivery do not lose or duplicate records.
12. Backup restore and customer export are demonstrated.
13. Licence expiry/revocation does not erase data or block export.
14. Critical/high defects are resolved or formally accepted.
15. A consenting pilot operator completes representative workflows and approves the result.

A feature enters MVP only for a demonstrated need, with documented workflow, permissions, integrity implications, testable acceptance criteria and understood cost. Scope changes update all affected product documents.