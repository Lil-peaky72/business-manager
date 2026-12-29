# Business Manager — User Roles and Permissions

**Status:** Owner-approved roles and permissions baseline; Milestone 1 closed 2026-12-28.

## 1. Authority boundary
The customer business owner controls the customer's business, branches, staff, roles, devices, products, stock, sales, purchasing, cash, financial records and reports. The vendor issues and controls software licences and provides support; vendor authority does not grant routine access to customer records or operational control.

## 2. Scope model
Every user belongs to a business tenant. Access may be scoped to business, selected branches, warehouses/locations, registers and operational responsibilities. Every query, mutation, export, background job and sync action must enforce tenant and branch scope. Hiding a button is not authorization.

## 3. Baseline roles
- **Business owner:** full authority inside own tenant; controls settings, branches, staff, permissions, reports, support authorization, export and recovery. Cannot control vendor signing keys/platform administration.
- **Business administrator:** delegated setup, staff and master-data administration; cannot replace owner or grant self owner authority.
- **Branch manager:** manages assigned branch operations and reviews branch activity; cannot access other branches or alter vendor licensing.
- **Salesperson:** creates/posts permitted sales; no protected discount override, refund or void unless separately granted.
- **Cashier:** records receipts/payments and manages assigned register; refund, adjustment and reconciliation override are separate permissions.
- **Stock controller/storekeeper:** records receipts, transfers and counts; adjustment creation and approval may be separated.
- **Purchasing officer:** creates orders and receipts; payment execution and high-value approval are separate.
- **Accountant/finance officer:** views permitted financial activity, records allocations/expenses/reconciliation; cannot rewrite posted source documents.
- **Auditor/read-only:** views explicitly granted records and reports; no posting or editing.
- **Vendor support agent:** no default access to customer operational records; exceptional access requires customer authorization, scope, expiry and audit.
- **Vendor licence administrator:** manually issues/renews/suspends/revokes licences and sees necessary licence metadata, not customer sales/stock/finance by default.

Roles are permission bundles and may be customized by the owner, subject to protected system constraints.

## 4. Permission catalogue
Suggested explicit actions:
- Business: business.view/update/export.
- Branch/location: branch.view/create/update; warehouse.view/manage.
- People: user.view/invite/disable; role.assign.
- Product/pricing: product.view/create/update/deactivate; price.view/update; discount.override.
- Inventory: stock.view/receive/transfer/count; stock.adjust.create/approve.
- Sales: sale.create/view/post; sale.discount.override.
- Returns: return.create/approve; refund.issue; credit_note.issue.
- Customers/payments: customer.view/create/update; customer.credit.configure; payment.receive/allocate/reverse.
- Purchasing/suppliers: purchase.create/approve; goods_receipt.post; supplier.manage; supplier_payment.record.
- Cash/expenses: cash.open/close/reconcile; cash.adjust.approve; expense.create/approve.
- Reporting/audit: report.view/export; audit.view/export.
- Devices/sync: device.view/revoke; sync.resolve.
- Settings: settings.financial.update; settings.numbering.update.
- Licensing: customer may view licence status; vendor-only licence actions remain isolated from tenant business permissions.

**Milestone 5 implementation note.** Implemented for products, prices, locations and stock, with three added codes: `category.manage`, `stock.opening` and `stock.reverse`. Default grants are in [Milestone 5](MILESTONE_5_IMPLEMENTATION.md#5-default-permissions).

**Milestone 6 implementation note.** Implemented for customers, sales, payments, returns and refunds. `return.approve` and `credit_note.issue` are not used yet. Default grants are in [Milestone 6](MILESTONE_6_SALES_BACKEND.md#4-permissions).

**Milestones 7 to 10 implementation note (proposed).** These codes were added beyond the list above and need the owner's approval, together with their default grants:

| Area | Added codes | Granted by default to |
|---|---|---|
| Suppliers | `supplier.view`, `cost.view`, `goods_receipt.reverse`, `supplier_invoice.record`, `supplier_invoice.reverse`, `supplier_payment.reverse`, `supplier_return.create` | Store Manager: view, manage, costs, prepare orders, receive, record invoices, send back. Inventory Clerk: view, receive |
| Cash | `cash.view`, `cash.account.manage`, `cash.opening`, `cash.transfer`, `cash.owner`, `cash.reverse` | Store Manager: view, transfer, open, close, reconcile. Cashier: open, close |
| Expenses | `expense.view` | Store Manager: view, request. Cashier: request |
| Sync | – (`device.view`, `sync.resolve` were listed) | Store Manager: `device.view` |

Approving orders, expenses and cash differences, paying suppliers, every reversal, `report.export` and `sync.resolve` are granted to nobody but the owner by default. Backup, restore, recovery code, key change, full export, licence, and connecting or cutting off computers are always owner only and are not permissions.

## 5. Separation of duties
Where configured, separate creation from approval for stock adjustments, refunds/credit notes, expenses, high-value purchases, supplier payments and cash variance adjustments. A user should not approve their own high-risk event unless the owner explicitly accepts that policy. Overrides are audited.

## 6. Account lifecycle
Owner/delegate creates named user; assigns role and branch scope; role changes are audited; disabling blocks future authorization under defined offline revocation policy; historical records retain original actor identity; user identities are not recycled. Device/session revocation is owner-controlled.

## 7. Offline permissions
Disconnected devices may use a locally verifiable permission snapshot under an approved expiry/revalidation policy. High-risk actions may require fresh authorization or be unavailable offline. Offline status must never silently elevate permissions. Exact cache and stale-user policy is a Milestone 2 decision.

## 8. Vendor support access
Default vendor access is limited to licence and necessary non-sensitive service metadata. Any customer-data support session requires explicit owner approval, stated purpose/scope, least privilege, expiry and audit; owner can revoke. Support must not gain transaction-posting authority unless separately authorized.

## 9. Acceptance principles
Every protected action has explicit permission; branch scope applies to direct access/API/export/sync; denied actions make no partial changes; sensitive approvals record actor/time/reason; vendor licence roles cannot read customer operational records by default.