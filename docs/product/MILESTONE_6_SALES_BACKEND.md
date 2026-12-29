# Milestone 6 — Wholesale Sales: Backend

**Status:** Backend implemented on `feat/milestone-6-sales-backend`; awaiting review. The frontend is not part of this delivery.
**Date:** 2026-12-29

## 1. What works

- **Sales:** drafts, quoting, posting, history. Several products and units per sale, quantity-tier prices, line discounts and price changes with permission.
- **Stock:** posting issues stock through the existing ledger in the same transaction. Too little stock, or any other failure, leaves nothing behind.
- **Payments:** paid, part-paid and credit sales; later payments against one or many sales; reversal of a mistaken payment.
- **Balances:** always derived from sales, payments and returns. Nothing stores a balance that could drift.
- **Returns:** partial and full, restocked or damaged. The value reduces the debt first; the rest is refunded or kept as customer credit.
- **Audit and permissions:** every change is recorded with its event in one transaction, and refused changes are recorded too.

## 2. Files

| Path | Change |
|---|---|
| `crates/business-manager-db/migrations/0005_sales.sql` | New migration |
| `crates/business-manager-db/src/lib.rs` | Registers it; upgrade tests |
| `crates/business-manager-operations/src/{customers,sales,payments,returns}.rs` | New services |
| `…/src/{amounts,pricing,stock,audit,lib}.rs` | Line rounding, shared price lookup, sale numbers in movement history, audit categories |
| `…/tests/sales.rs` | New tests |
| `src-tauri/src/{operations_commands,lib}.rs`, `src-tauri/tests/*` | 21 commands; app-boundary test |
| `src/Shell.tsx`, `src/operations/AuditPanel.tsx` | Labels only: groups for the new permissions and audit categories on existing screens |
| `src/operations/operations.test.tsx` | Fixes a Milestone 5 test that failed at random |
| `docs/architecture/SALES_CONTRACTS.md` | Frontend contract |

## 3. Database

Migration 0005 is additive. Tables: `customer`, `sale`, `sale_line`, `sale_return`, `sale_return_line`, `payment`, `payment_reversal`, `customer_credit`, `allocation`. Views: `sale_balance` and `customer_credit_balance`, the only definitions of what is owed and what credit is left.

The database itself also refuses to: change a posted sale, payment, return or allocation; post a sale whose totals differ from its lines; return more than was sold; settle more than is owed or was paid; settle one branch's sale with another branch's money; or link records of different businesses.

`customer_credit` is the `credit_note` of DATABASE_DESIGN, renamed so that it is not mistaken for a statutory document.

## 4. Permissions

| Permission | Store Manager | Seller | Cashier |
|---|---|---|---|
| `customer.view` | ✓ | ✓ | ✓ |
| `customer.create` | ✓ | ✓ | |
| `customer.update` | ✓ | | |
| `sale.view`, `sale.post` | ✓ | ✓ | ✓ |
| `sale.create` | ✓ | ✓ | |
| `sale.discount.override` | ✓ | | |
| `payment.receive` | ✓ | | ✓ |
| `payment.allocate`, `return.create`, `refund.issue` | ✓ | | |
| `customer.credit.configure`, `payment.reverse` | owner only | | |

This follows the approved role baseline: a seller prepares sales and can post credit sales, and a cashier completes drafts and takes the money. The owner can change it. The upgrade adds only these new permissions to existing roles, so anything the owner removed earlier stays removed.

## 5. Tests

Run locally on Linux on 2026-12-29:

| Check | Result |
|---|---|
| Database crate: `cargo test` | 26 passed, 0 failed |
| Identity crate: `cargo test` | 11 passed, 0 failed |
| Operations crate: `cargo test` | 42 passed, 0 failed (17 are the new sales scenarios) |
| Desktop workspace: `cargo test --workspace --locked` | 18 passed, 0 failed |
| `cargo fmt --check` and `cargo clippy -D warnings` on the three crates | Clean |
| `npm run typecheck`, `npm run build`, `npm test` | Passed; 25 tests |

`tests/sales.rs` uses the real encrypted database. After each scenario it checks that debts and credits equal sales, returns, payments and refunds; that each customer statement matches the balance; that stock matches the ledger; and that the audit chain is intact.

| Required test | Covered by |
|---|---|
| 1, 3, 4 Cash sale, several products, tier prices | `cash_sale_of_several_products_uses_tier_prices_and_issues_stock` |
| 2, 8, 9 Credit sale, partial and full payment | `credit_sale_is_paid_off_in_parts` |
| 5, 7 Insufficient stock, rollback | `a_sale_that_fails_leaves_nothing_behind` |
| 6 Invalid product or unit | `invalid_products_units_and_quantities_are_refused` |
| 10 Duplicate payment | `a_payment_is_never_posted_twice` |
| 11, 13, 14, 15 Full, excessive and duplicate return, stock restored | `a_full_return_restores_stock_and_refunds_exactly_once` |
| 12, 16 Partial return, balance reconciliation | `partial_returns_add_up_and_settle_debt_before_giving_credit` |
| 17 Concurrent sales | `concurrent_sales_cannot_oversell` (8 connections, stock for 3) |
| 18 Concurrent payments | `concurrent_payments_and_returns_cannot_corrupt_balances` |
| 19 Isolation | `branches_and_businesses_are_isolated` |
| 20 Permissions | `roles_split_selling_paying_and_refunding` |
| 21 Audit | `audit_history_matches_what_happened` |

## 6. Open owner decisions, and what is done meanwhile

| Decision | Interim behaviour |
|---|---|
| D-10 Rounding | Half-up to the cent, once per line, as recommended in ARCHITECTURE_DECISIONS. It lives in one function |
| D-09 Credit policy | Credit is off for each customer until the owner allows it. The limit is optional. No due dates |
| D-02 Tax and document content | No tax fields, rates or documents |
| D-03 Numbering | Provisional: `MAIN-SAL-`, `MAIN-PAY-`, `MAIN-RTN-`, `MAIN-RFD-` |
| D-13 Payment methods | Cash, bank and mobile money recorded by hand |
| Returns and payments at another branch | Original branch only |
| Shared balance between branches | Own branches only. The credit limit still counts the whole business |

## 7. Known limitations

- **There is no sales screen yet**, so the app cannot be used to sell until the frontend is built.
- Only the owner can sign in. Staff rules are tested but not usable in the app until employee sign-in exists.
- A sale draws from one location.
- Discounts are per line. Any discount needs permission; there is no allowed percentage, because none has been approved.
- A payment above the debt is refused, not held as an advance.
- Returns have one step, not a request and an approval. Quarantine is not offered, because nothing yet releases quarantined goods.
- A walk-in payment and a refund cannot be reversed.
- Existing customer debts cannot be entered (D-26). Cash registers, cost and margin are not included (D-27).
- Nothing is written to the sync outbox yet.

## 8. Remaining risks

- The migration is permanent once applied, and the app does not back itself up first. Copy `business.db` and `database.key` before opening real data.
- Rounding and the default permissions should be confirmed before real use.
