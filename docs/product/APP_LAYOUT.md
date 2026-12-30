# Application Layout

**Status:** Layout supplied by the owner on 2026-12-29 as a picture. Purchasing and Cash & Expenses were added to its sidebar on 2026-12-30, in the same look, because the picture had no place for them. It replaces the seven-module navigation in section 6 of PRODUCT_REQUIREMENTS.

The names and figures in the picture were samples. None of them is in the app: every figure comes from the local database.

## Pages

| Sidebar | What it holds | Shown when the role has |
|---|---|---|
| Dashboard | Overview | Always; figures the role may not see are left out |
| Sales & Products | New sale, sales history, products, categories and units, prices | A sales, product or price permission |
| Inventory | Stock, products to buy again, movements, transfers, warehouses and locations | A stock or warehouse permission |
| Purchasing | Purchase orders, deliveries, supplier invoices, payments and credits, suppliers | `supplier.view` |
| Customers | Customers, credit terms, statements, payments, refunds | `customer.view` |
| Cash & Expenses | Money accounts, expenses, shifts and counts, all movements | A cash or expense permission |
| Employees | Staff records, and who may sign in with which roles | `employee.view` |
| Roles & Permissions | Roles and what each may do | `role.view` |
| Audit History | Read-only events | `audit.view` |
| Business Settings | Business profile, stock cost, backup and recovery, computers, licence, system health | Always; staff see the profile, computers and health |
| Reports | Sales overview, and 17 reports to print or save for Excel | Any permission a report needs |
| Help & Support | How to do common tasks | Always |

Hiding a page is a convenience. The backend checks permission on every call.

## Where the dashboard figures come from

| Item | Source |
|---|---|
| Total Sales (This Month) | Posted sales less returns, this month to date. Compared with the same days last month |
| Products in Stock | Products with stock at any location. Compared with 30 days ago |
| Total Employees | The owner and active employees. Compared with 30 days ago |
| Percentages | "No earlier figure" when there is nothing to compare with |
| System Health | Share of seven checks that pass: database file, linked records, stock, customers, suppliers, cash, audit history |
| Recent Activity | The latest audit events |
| Business Profile | Business Settings. The TIN is shown only; it is not checked or sent anywhere |
| Employee Overview, Role Distribution | Active employees by position |
| Security & Access | The same health checks, and the roles that have permissions |
| Bell | Transfers in transit, entries waiting for approval and similar items that need attention |
| Search | Products, employees, customers, suppliers and sales that the role may see |
| Quick Actions | The six in the picture. Staff see the ones their roles allow, then others such as New Sale |

## Outside the pages

- **Before sign-in:** set up, join another branch's business, restore a backup, sign in, forgotten password, first own password.
- **Lock:** 15 minutes without use, or *Lock this screen*. The same person goes on where they stopped.
- **Licence:** a notice each day in the last month, and a closed screen after it. See the [licensing contract](../architecture/LICENSING_CONTRACT.md).
- **Printing** leaves out menus and buttons, adds the business's details, and says that the page is not a fiscal receipt or tax invoice.

## Window

The app draws its own title bar and starts maximised. The window may only be moved, minimised, maximised and closed from the page; no other window control is allowed.
