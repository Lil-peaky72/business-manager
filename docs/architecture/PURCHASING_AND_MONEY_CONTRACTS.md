# Purchasing and Money Contracts (Milestones 7 and 8)

**Status:** Implemented and tested on `feat/m7-m12-backend-foundations`. Awaiting owner review.

Tables: migrations `0007_purchasing.sql` and `0008_money.sql`. Services: `suppliers`, `purchasing`, `payables`, `money` in `crates/business-manager-operations`. Command list and payloads: [Frontend integration](FRONTEND_INTEGRATION_M7_M12.md).

## 1. What each step changes

| Step | Stock | Owed to supplier | Money |
|---|---|---|---|
| Purchase order saved or approved | No | No | No |
| Delivery received | Accepted quantity goes in; damaged quantity is recorded only | No | No |
| Supplier invoice recorded | No | Goes up | No |
| Supplier paid | No | Goes down | Goes out |
| Goods sent back | Goes out | Goes down, through a credit, if they were invoiced | No |
| Supplier credit recorded or used | No | Goes down | No |
| Supplier gives money back | No | Uses up a credit | Comes in |

Each row is one database transaction. It either happens completely, with its audit event, or not at all.

## 2. Purchasing rules

- An order moves from `draft` to `approved`, then ends with a reason: cancelled if nothing arrived, otherwise closed short. Approval freezes it. The person who prepared it cannot approve it unless they are the owner.
- How much of an order has arrived is worked out from deliveries. Partial, complete and over-deliveries are supported. Damaged goods, or more than was ordered, need a note.
- A delivery can also be recorded without an order.
- An invoice may not charge for more than was delivered and kept. A price different from the delivery's recorded cost is allowed and shown in reports as `priceDifference`.
- A repeated supplier reference is refused until the user confirms that it is a different document.
- A payment may not exceed what is owed. Advance payments to suppliers are not supported yet.
- Balances are never typed or stored. They are the sum of invoices, credits and payments.
- Mistakes are corrected by reversal, in the opposite order: payment, then invoice, then delivery.

## 3. Money rules

- `cash_entry` is append-only and is the only authority for where money is. An account's balance is the sum of its entries.
- Every customer payment, refund, supplier payment, supplier refund, expense, transfer, opening balance, owner contribution, owner withdrawal and accepted count difference posts its entry in its own transaction. A payment without its cash movement cannot exist.
- Each branch starts with Cash, Bank and Mobile money accounts. A payment uses the usual account of its method unless another is named.
- A cash account cannot go below zero. **This is a default, not an approved policy.** Bank and mobile money accounts may, because a bank can allow it.
- An expense requested by one person is approved by another. The owner may record one directly.
- A shift opens and closes with a count of the cash. A difference waits for a person other than the one who counted, unless the owner accepts it.
- Transfers between accounts are inside one branch, move the same amount out and in, and create no money.
- This is a record of money movements. It is not a double-entry general ledger (D-11).

## 4. Preventing double and wrong postings

| Risk | Guard |
|---|---|
| Double click, retry, lost answer | `requestId`: the same request returns the first result; the same id with other content is refused |
| Two people spending the same cash | Balance is checked inside the write transaction |
| Two edits of one record | `version` must match; otherwise a conflict is returned |
| Editing history | Triggers refuse updates and deletes on posted records |
| Rounding | Amounts are integers in the smallest unit; text over IPC; no floating point |
| Records drifting apart | `supplier_balances` and `cash_ledger` checks in System Health recompute both from their sources |

## 5. Costing

`costing.rs` replays the stock ledger with a moving weighted average for the whole business. D-27 is still open, so every cost figure is labelled an estimate, nothing calculated is stored, and choosing another method later changes no records. Goods received without a cost make that product's cost unknown until its stock runs out; an unknown cost is shown as unknown, never as zero.
