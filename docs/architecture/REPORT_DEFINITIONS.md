# Report Definitions (Milestone 9)

**Status:** Implemented and tested. Cost and profit figures are estimates, by moving average or FIFO as the customer chooses under Business Settings, Stock cost.

All reports have one shape: `columns`, `rows`, `totals`, `notes`. They are calculated from posted records each time. Nothing is cached.

## 1. Common rules

- **Period:** `dateFrom` and `dateTo` are inclusive business dates. Reports marked *now* take no period.
- **Branches:** a report covers only branches where the user holds **every** permission it needs, and lists them. Asking for another branch is refused.
- **Unknown values** are `null`, and make their total `null`. They are never counted as zero.
- **Reversals** count on the day of the reversal, so a closed day does not change.
- **Export** needs `report.export`, is audited, and gives CSV in UTF-8. Text that a spreadsheet would run as a formula is disarmed. The file is not encrypted. Headings and notes are written out for people; `key` stays the stable name.

## 2. Reports

| `kind` | Needs | Calculation |
|---|---|---|
| `sales_by_product`, `_category`, `_seller`, `_branch`, `_day`, `_month` | `sale.view` | Net = line totals of posted sales − returns, each on its own date |
| `sales_by_customer` | + `customer.view` | Same |
| `purchases_by_supplier` | `supplier.view`, `cost.view` | Invoiced − credited = net; paid is separate |
| `purchases_by_product` | same | Quantity accepted and damaged, recorded cost, amount invoiced, and difference from the delivery's recorded cost |
| `stock_on_hand` (now) | `stock.view` | Quantity per location. Value only with `cost.view`. Goods on the way are left out |
| `stock_movements` | `stock.view` | Opening + received − sold + returned ± transfers ± adjustments = closing |
| `customer_balances` (now) | `customer.view` | Unpaid sales by age since the sale (0–30, 31–60, 61–90, over 90 days) − available credit |
| `supplier_balances` (now) | `supplier.view` | Unpaid invoices by days past the due date − available credit. No due date counts as not due |
| `expenses` | `expense.view` | Expense entries less reversals, by category |
| `cash` | `cash.view` | Opening + in − out = closing, per account |
| `profit` | `sale.view`, `cost.view`, `expense.view` | See below |
| `staff_activity` | `audit.view` | Per person: audit events, sales, payments, reversals and returns, refused attempts |

## 3. Profit summary

```text
sold − returned                         = netSales
netSales − estimated cost of goods sold = grossProfit
grossProfit − stock losses − expenses   = result
```

- Stock losses are counts and corrections, and goods lost or damaged on a transfer.
- If any cost in the period is unknown, gross profit and result are unknown and the note `cost_incomplete` appears.
- This is not a full set of accounts: it has no depreciation, loans, unpaid expenses or owner's capital. The note `not_full_accounts` says so.

## 4. Checks

The tests compare every sales grouping with each other and with the Milestone 6 sales report, balances with customer and supplier statements, cash with the cash position, and stock with the ledger. A further test requires all 17 reports to be identical after a backup and restore, and after a rebuild through the central service.
