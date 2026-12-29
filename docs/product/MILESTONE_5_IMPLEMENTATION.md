# Milestone 5 — Products, Inventory, Warehouses and Audit

**Status:** Implemented on `feat/milestone-5-complete`; awaiting review
**Date:** 2026-12-29

## 1. What was implemented

| Area | Delivered |
|---|---|
| Products | Create, search, filter, view, edit, activate, deactivate; SKU unique per business ignoring case; descriptions; categories; base unit and quantity precision (0–6 decimals) that lock once anything depends on them |
| Categories | Tree up to five levels; create, edit, move, deactivate, reactivate; cycles refused; no deactivation while active subcategories or active products use it |
| Units | Business unit list; per-product conversions as integer numerator/denominator; separate selling and purchase flags; retire and replace instead of edit |
| Prices | Default price and quantity breaks per selling unit; start and optional end dates; history; "which price applies" lookup |
| Locations | Warehouses and shop floors under a branch; create, edit, activate, deactivate; stock per location. Creating a branch was added because branch assignment needs more than the seeded branch |
| Stock | Opening stock, receipts, adjustments, counts, transfers with partial receipt, damage and shortage, reversals, movement history, balances |
| Audit | One history for all modules; search, category, employee and date filters; event details with before/after |
| Permissions | 18 new permissions, managed on the existing Roles & permissions screen |

### Rules worth knowing
- **Quantities and money are integers.** Entry is exact decimal text. A quantity that does not convert exactly into the base unit is refused, never rounded.
- **Prices are never edited.** A new price ends the earlier one the day before. With an end date, the earlier price resumes afterwards. A price cannot start in the past. A scheduled later price must be removed before it can be overlapped.
- **A default price means "any quantity".** It is stored with a minimum of one scaled base unit.
- **The ledger is append-only.** `stock_balance` is a projection updated in the same transaction and can be rebuilt from the ledger.
- **Stock cannot go below zero.** If one line fails, the whole entry fails.
- **Opening stock is allowed once per product and location**, unless every earlier movement was reversed.
- **Adjustments and counts need approval by a second person.** Only the owner may approve their own (USER_ROLES section 5).
- **Counts use a cut-off.** The expected quantity is taken from when the count sheet was opened, so stock that moves during a count is not lost.
- **Transfers are two events.** Dispatched stock is in neither location until received. Damaged and short quantities never become stock and need a reason. A transfer can be cancelled only before anything arrives.
- **Repeated requests post once.** Each form carries a request ID stored in `command_receipt`.

## 2. Database migration

`0004_inventory.sql` is additive; migrations 0001–0003 are unchanged.

- Tables: `unit`, `category`, `product`, `product_unit`, `price`, `location`, `stock_document`, `stock_document_line`, `stock_transfer`, `stock_transfer_line`, `stock_transfer_receipt`, `stock_transfer_receipt_line`, `stock_movement`, `stock_balance`, `default_role_permission`.
- Triggers back up the services: movements, lines and prices cannot be rewritten or deleted; conversions keep their meaning; active prices cannot overlap; documents follow a fixed status order.
- Existing staff roles named Store Manager, Seller, Cashier or Inventory Clerk receive the default permissions below. Custom roles are not changed.

One `stock_document` table holds openings, receipts, adjustments and counts, in place of the separate count and adjustment tables in DATABASE_DESIGN section 4. They share the same header, approval and reversal rules.

## 3. Backend

`crates/business-manager-operations` holds the business rules.

| Module | Responsibility |
|---|---|
| `context` | Opens a verified session inside each transaction; permission and branch checks; request replay; records denials |
| `amounts` | Exact quantity and money arithmetic |
| `catalog`, `pricing`, `locations` | Master data |
| `stock` | Ledger, balances, documents, approval, reversal |
| `transfers` | Dispatch, receipt, cancellation |
| `audit` | The only audit writer, also used by employee and role administration, plus search and chain verification |

`stock::post_sale_issue` and `stock::post_sale_return` are the integration points for the Sales module. They are tested, and no command exposes them.

### Commands (`src-tauri/src/operations_commands.rs`)
- Session: `my_permissions`
- Catalogue: `list_categories`, `create_category`, `update_category`, `set_category_active`, `list_units`, `create_unit`, `update_unit`, `list_products`, `product_options`, `get_product`, `create_product`, `update_product`, `set_product_active`, `add_product_unit`, `set_product_unit_use`, `retire_product_unit`
- Prices: `list_prices`, `set_price`, `remove_price`, `applicable_price`
- Locations: `list_branches`, `create_branch`, `list_locations`, `create_location`, `update_location`, `set_location_active`
- Stock: `list_balances`, `stock_position`, `list_movements`, `list_stock_documents`, `get_stock_document`, `create_stock_document`, `approve_stock_document`, `reject_stock_document`, `reverse_stock_document`
- Transfers: `list_transfers`, `dispatch_transfer`, `receive_transfer`, `cancel_transfer`
- Audit (read only): `search_audit`, `audit_actors`

Commands take no user, business or device identifier; unknown input fields are rejected. Failures return `{ code, message, field }`, with `code` one of `not_authenticated`, `permission_denied`, `not_found`, `invalid`, `conflict`, `insufficient_stock`, `unavailable`, `storage`. Storage details are logged, not sent to the screen.

## 4. Frontend

`src/operations/` adds five tabs under Products & Inventory: Stock, Products, Categories & units, Prices, and Warehouses & locations. `AuditPanel` replaces the earlier table under Administration and also opens from Reports & Audit. Shared controls moved from `Shell.tsx` to `src/ui.tsx`. The dashboard design is unchanged; its activity list now shows readable action names.

## 5. Default permissions

| Permission | Store Manager | Inventory Clerk | Seller | Cashier |
|---|---|---|---|---|
| `product.view` | ✓ | ✓ | ✓ | ✓ |
| `product.create`, `product.update`, `product.deactivate`, `category.manage` | ✓ | | | |
| `price.view` | ✓ | | ✓ | ✓ |
| `price.update` | ✓ | | | |
| `warehouse.view` | ✓ | ✓ | | |
| `warehouse.manage` | ✓ | | | |
| `stock.view` | ✓ | ✓ | ✓ | |
| `stock.receive`, `stock.transfer`, `stock.count`, `stock.adjust.create` | ✓ | ✓ | | |
| `stock.adjust.approve` | ✓ | | | |
| `stock.opening`, `stock.reverse`, `branch.create` | | | | |

The owner always holds every permission. Catalogue and price changes affect every branch, so they need a role assigned business-wide. Stock and location work can be limited to one branch.

## 6. Audit coverage

| Category | Actions |
|---|---|
| Products & units | `product.created/updated/activated/deactivated`, `product_unit.added/updated/retired`, `unit.created/updated` |
| Categories | `category.created/updated/deactivated/reactivated` |
| Prices | `price.created/superseded/cancelled/ended` |
| Locations | `branch.created`, `location.created/updated/activated/deactivated` |
| Stock | `stock.opening_posted`, `stock.receipt_posted`, `stock.adjustment_requested/posted`, `stock.count_submitted/posted`, `stock.request_rejected`, `stock.document_reversed` |
| Transfers | `transfer.dispatched/received/cancelled` |
| Denied | `access.denied`, for refused changes |

An event commits in the same transaction as its change, so a failed change leaves no success event. A denial is written separately after the refused transaction rolls back. Refused reads are not recorded. Events continue the Milestone 4 hash chain, and earlier history is untouched.

## 7. Tests run

Run locally on Linux on 2026-12-29, after merging `main` at `13d9dcd`. **No CI was run or checked**, as instructed.

| Check | Result |
|---|---|
| Database crate: `cargo test` | 25 passed, 0 failed |
| Identity crate: `cargo test` | 11 passed, 0 failed |
| Operations crate: `cargo test` | 22 passed, 0 failed |
| Desktop workspace: `cargo test --workspace --locked` | 18 passed, 0 failed |
| `cargo fmt --check` and `cargo clippy -D warnings` on the three crates | Clean |
| `npm run typecheck`, `npm run build` | Passed |
| `npm test` | 25 passed, 0 failed |
| End-to-end run in a browser | Passed |

The end-to-end check drove the built interface in Chromium against the real commands and an encrypted database file, using a temporary test bridge that is not in the repository. It covered the brief's steps 1 to 11, plus count, approval, reversal and a restart. Balances after the restart matched a hand calculation. Step 12 is covered by the backend and component tests.

## 8. Fixed along the way

`main` at `2127ffb` does not compile: `access_control_commands.rs` converted an error with `?` into a type that does not support it. This branch corrects that line.

## 9. Known limitations

- **Only the owner can sign in.** Employee sign-in is outside Milestone 4 and was not part of this brief. Role, branch and separation-of-duties rules are enforced and tested in the backend, but staff cannot use them in the running app yet.
- **Windows was not tested here.** The app protects its key with Windows DPAPI, so a Windows build and an owner acceptance test are still needed.
- **No backup is taken before the upgrade.** The migration runs in one transaction and rolls back on failure, but the verified pre-migration backup in DATABASE_INTERFACE is not connected yet (`main` now has the low-level backup function). Copy `business.db` and `database.key` before the first run on real data.
- Business dates use this computer's clock and time zone.
- Stock changes are not written to the sync outbox. Synchronisation is a later milestone.
- Lists show at most 200 products, 500 balances, 100 stock entries and 100 transfers at once. Movement and audit history have paging.
- Supplier names on receipts are free text until the Purchasing module exists.
- Default permissions given to existing roles by the migration are not audit events.

## 10. Open owner decisions

| Decision | How it is handled now |
|---|---|
| D-27 Costing method | Unit cost can be recorded on opening stock and receipts. No valuation, profit or margin is calculated |
| D-03 Document numbering | Provisional references such as `MAIN-RCV-000001` |
| D-04 Negative stock | Blocked, with no override |
| D-10 Precision | Chosen per product; unsupported fractions refused |
| D-02 Tax | No tax rates or assumptions |
| D-25 Several computers | One computer only |
