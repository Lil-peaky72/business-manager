# Gemini Desktop Prototype v1 — Review Notes

**Artifact:** `business-manager-gemini-v1.html`  
**Origin:** Gemini-generated standalone HTML prototype, supplied by the product owner.  
**Status:** Provisional design artifact only. Not production software and not an approved business workflow.

## What is represented

The prototype contains a desktop application shell and 20 navigable screen concepts covering sign-in, business setup, dashboard, sales, checkout, sales history, products, inventory, warehouses, customers, suppliers, purchasing, cash, expenses, reports, employees, audit history, synchronization, licensing and settings.

It includes local UI simulations for offline status, stock conflicts, expired licensing, role switching, sale entry, returns and Excel-compatible export. Its records are synthetic demonstration data.

## Product boundary: fiscal receipts

Fiscal receipt issuance is explicitly outside the authorized scope. This prototype must not be interpreted as approval to issue fiscal receipts or integrate with TRA/EFD.

Visible sale references are labelled as internal sale records. The settings copy-width control is explicitly described as a non-fiscal internal transaction copy. No fiscal receipt workflow is represented.

## Important limitations — do not treat simulated behavior as implemented

- The prototype is a single-browser in-memory simulation. It has no SQLite persistence, backend, actual network synchronization, device-to-device LAN coordination, authentication, or production licensing.
- The Sync Now action clears a local demo counter; it does not contact a server or synchronize data.
- Conflict actions remove the displayed conflict from the demo list; they do not reconcile stock movements or establish a safe concurrency policy.
- Completing a sale appends a demo sale and audit row, but does not decrement stock, allocate payments to a ledger, or update the customer's balance.
- The return/refund action changes the sale's displayed status; it does not create linked stock, cash, customer-credit or supplier events.
- The role toggle is a visual demonstration, not an authorization system. It must not be used as evidence of secure role enforcement.
- Licence activation is simulated. There is no signed licence validation or vendor control service.
- Dashboard/report figures are hard-coded examples and do not reconcile from the displayed records.
- Excel export creates Excel-compatible SpreadsheetML with an `.xls` extension, not a native `.xlsx` workbook. CSV export is also provided in selected screens.
- The prototype has not received browser-rendered visual QA, accessibility testing or Windows display-scaling verification.

## Corrections applied before inclusion

- Added an explicit notice that only internal transaction records are represented and no fiscal receipt or TRA/EFD issuance is authorized.
- Changed visible invoice terminology and `INV-` references to internal sale references.
- Changed the print-width setting to an explicitly non-fiscal internal transaction copy.
- Removed the hard-coded gross-margin percentage because no stock-costing method has been approved.
- Adjusted the sample cooking-oil cart quantity to fit the displayed local stock.
- Made the checkout action blocked for every role when the displayed local stock is insufficient, consistent with the proposed block-by-default guardrail. The final policy remains an owner decision.
- Added an explicit note that multi-PC local-network operation is not implemented and remains unresolved.

## Requirements gaps to carry forward

1. **Multiple PCs without internet:** define whether counters in one shop coordinate over a local network, and how local authority, device availability and data conflicts work.
2. **Opening balances and migration:** define workflows for existing customer debts, supplier debts, opening stock quantities/values and opening cash.
3. **Stock costing:** approve a costing method before producing reliable inventory valuation, cost of goods sold or gross-profit reports.
4. **Offline overselling:** define device-level stock allocation/reservation or another explicit concurrency policy. Never silently overwrite stock history or use last-write-wins.
5. **Fiscal receipts:** remain excluded unless the owner explicitly authorizes that scope. Legal treatment of any future commercial documents remains an open decision and must not be assumed by the prototype.

## Appropriate use

Use this artifact to discuss screen hierarchy, navigation, density, visual language and possible interaction patterns. Treat every workflow, calculation, permission and operational status as illustrative until implemented against approved requirements and verified with tests.

This prototype is kept separate from production application code and does not approve Milestone 1 or close any open product decisions.
