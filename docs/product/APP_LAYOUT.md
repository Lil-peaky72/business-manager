# Application Layout

**Status:** Layout supplied by the owner on 2026-12-29 as a picture. It replaces the seven-module navigation in section 6 of PRODUCT_REQUIREMENTS.

The names and figures in the picture were samples. None of them is in the app: every figure comes from the local database.

## Pages

| Sidebar | What it holds | Shown when the role has |
|---|---|---|
| Dashboard | Overview | Always; figures the role may not see are left out |
| Sales & Products | New sale, sales history, products, categories and units, prices | A sales, product or price permission |
| Inventory | Stock, movements, transfers, warehouses and locations | A stock or warehouse permission |
| Customers | Customers, credit terms, statements, payments, refunds | `customer.view` |
| Employees | Staff records | `employee.view` |
| Roles & Permissions | Roles and what each may do | `role.view` |
| Audit History | Read-only events | `audit.view` |
| Business Settings | Business profile and system health | Always; only the owner can save |
| Reports | Sales, returns, payments, best sellers for a period | `sale.view` |
| Help & Support | How to do common tasks | Always |

Hiding a page is a convenience. The backend checks permission on every call.

## Where the dashboard figures come from

| Item | Source |
|---|---|
| Total Sales (This Month) | Posted sales less returns, this month to date. Compared with the same days last month |
| Products in Stock | Products with stock at any location. Compared with 30 days ago |
| Total Employees | The owner and active employees. Compared with 30 days ago |
| Percentages | "No earlier figure" when there is nothing to compare with |
| System Health | Share of five checks that pass: database file, linked records, stock ledger, customer balances, audit history |
| Recent Activity | The latest audit events |
| Business Profile | Business Settings. The TIN is shown only; it is not checked or sent anywhere |
| Employee Overview, Role Distribution | Active employees by position |
| Security & Access | The same health checks, and the roles that have permissions |
| Bell | Transfers in transit, entries waiting for approval and similar items that need attention |
| Search | Products, employees, customers and sales that the role may see |

## Not in the layout

Purchasing & Suppliers and Cash & Expenses have no page. They are still required by PRODUCT_REQUIREMENTS and need a place in the layout when they are built.

## Window

The app draws its own title bar and starts maximised. The window may only be moved, minimised, maximised and closed from the page; no other window control is allowed.
