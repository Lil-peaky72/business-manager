# Sales, Payments and Returns — Frontend Contract

**Status:** Stable for Milestone 6 frontend work. Source of truth: `src-tauri/src/operations_commands.rs` and the types in `crates/business-manager-operations`.

## 1. Rules for every call

- Call with Tauri `invoke(command, args)`. Argument and field names are camelCase. **Unknown fields are rejected.**
- Never send a business, user, device or role. The signed-in session supplies them.
- **Money and quantities are text.** Send `"13500.50"` or `"13,500.50"`; receive `"13,500.50"`. Never calculate totals with JavaScript numbers: call `quote_sale` or `preview_return`.
- Dates are `YYYY-MM-DD`. `null` and a missing optional field mean the same.
- **`requestId`**: create one ID when a form opens and keep it for every retry of that form. The same ID with the same content returns the first result and posts nothing. Once it has succeeded, the same ID with different content is a `conflict`. A failed request is not remembered, so the user can correct the form and send it again. Use 8–64 letters, digits or hyphens; `newRequestId()` in `src/operations/api.ts` does this.
- Errors are `{ code, message, field }`. `message` can be shown as it is.

| `code` | Meaning for the screen |
|---|---|
| `invalid` | Fix the input; `field` names it when known |
| `insufficient_stock` | Not enough stock at the location; nothing was saved |
| `conflict` | State changed: price moved, draft edited elsewhere, already closed, repeated reference, credit not allowed or over the limit |
| `permission_denied` | The user may not do this |
| `not_found` | The record does not exist in this business |
| `not_authenticated` | Sign in again |
| `unavailable`, `storage` | Local database problem; nothing was changed |

## 2. Shared shapes

```ts
type Tender = { method: "cash" | "bank" | "mobile_money"; reference?: string | null; allowRepeatedReference?: boolean };
type SaleLineInput = { productUnitId: string; quantity: string; unitPrice?: string | null; discount?: string | null };
type SaleInput = { locationId: string; customerId?: string | null; note?: string | null; lines: SaleLineInput[] };
type DraftRef = { id: string; version: number };
```

- `unitPrice`: leave out to use the set price for that quantity. A different price, or any `discount`, needs `sale.discount.override`. `discount` is an amount off the whole line.
- `customerId: null` is a walk-in customer, who must pay in full.
- One line per product unit. The same product may appear once per unit, such as piece and carton.
- The location decides the branch. All lines come from that location.

## 3. Sales

| Command | Arguments | Returns | Permission |
|---|---|---|---|
| `quote_sale` | `input: SaleInput, draftId?` (the draft being edited, so its approved prices count) | `Quote` | `sale.create` |
| `save_sale_draft` | `requestId, draft: DraftRef \| null, input: SaleInput` | `Sale` | `sale.create` |
| `discard_sale_draft` | `draft: DraftRef` | `Sale` | `sale.create` |
| `post_sale` | `requestId, input: PostSaleInput` | `Sale` | `sale.post`, plus those below |
| `list_sales` | `filter: SaleFilter` | `{ items: SaleSummary[], hasMore }` | any sale permission |
| `get_sale` | `id` | `Sale` | any sale permission |

```ts
type Quote = { currency: string; subtotal: string; discount: string; total: string; lines: QuoteLine[] };
type QuoteLine = { productUnitId: string; sku: string; productName: string; unitName: string; quantity: string;
  listPrice: string | null; unitPrice: string; discount: string; total: string; isOverride: boolean;
  available: string; baseUnit: string; enoughStock: boolean };

type PostSaleInput = {
  draft?: DraftRef | null; sale?: SaleInput | null;   // exactly one
  expectedTotal: string;                              // the total shown to the customer
  useCredit?: string | null;                          // customer credit, used first
  payment?: { amount: string; tender: Tender } | null; // null: entirely on credit
};

type SaleFilter = { search?: string; status?: "draft" | "posted" | "discarded"; customerId?: string; locationId?: string;
  unpaidOnly?: boolean; dateFrom?: string; dateTo?: string; limit?: number /* ≤200, default 50 */; offset?: number };

type SaleSummary = { id: string; number: string | null; status: "draft" | "posted" | "discarded"; version: number;
  branchId: string; branchName: string; locationId: string; locationName: string;
  customerId: string | null; customerName: string | null; businessDate: string; createdByName: string; postedByName: string | null;
  currency: string; total: string; returned: string; outstanding: string;
  paymentState: "unpaid" | "part_paid" | "paid" | null; returnState: "none" | "partial" | "full" };

type Sale = SaleSummary & { note: string; postedAt: string | null; subtotal: string; discount: string;
  lines: SaleLine[]; payments: Payment[]; returns: { id: string; number: string; businessDate: string; total: string; reason: string }[];
  canEdit: boolean; canPost: boolean; canReceivePayment: boolean; canReturn: boolean };

type SaleLine = { id: string; productId: string; productUnitId: string; sku: string; productName: string; unitName: string;
  quantity: string; listPrice: string | null; unitPrice: string; discount: string; total: string;
  isOverride: boolean; overrideByName: string | null; baseUnit: string; baseQuantity: string;
  returned: string; returnable: string; returnableInUnit: string | null };
```

Posting:
- Posting a new `sale` also needs `sale.create`; a `payment` needs `payment.receive`; `useCredit` needs `payment.allocate`.
- If the total no longer matches `expectedTotal`, posting stops with `conflict`. Quote again and show the new total.
- `payment.amount` is the amount kept, not the cash handed over. Work out change on screen only.
- A draft reserves no stock and is priced again when posted. A price or discount approved on a draft line stays valid while that line is unchanged, so a cashier can complete a sale a manager approved.

`total` is what was sold and never changes. `outstanding` already allows for payments and returns.

## 4. Customers

| Command | Arguments | Returns | Permission |
|---|---|---|---|
| `list_customers` | `filter: { search?, status?, owingOnly?, limit?, offset? }` | `{ items: Customer[], hasMore }` | `customer.view` |
| `get_customer` | `id` | `Customer` | `customer.view` |
| `create_customer` | `input: { name, phone?, note? }` | `Customer` | `customer.create` |
| `update_customer` | `id, version, input` | `Customer` | `customer.update` |
| `set_customer_active` | `id, version, active` | `Customer` | `customer.update` |
| `configure_customer_credit` | `id, version, allowed, limit: string \| null` | `Customer` | `customer.credit.configure` |
| `customer_statement` | `id, dateFrom, dateTo` | `Statement` | `customer.view` |

```ts
type Customer = { id: string; name: string; phone: string; note: string; isActive: boolean; version: number;
  creditAllowed: boolean; creditLimit: string | null; owed: string; credit: string; balance: string };
type Statement = { customer: Customer; currency: string; dateFrom: string | null; dateTo: string | null;
  openingBalance: string; closingBalance: string;
  entries: { kind: "sale" | "payment" | "payment_reversal" | "return" | "refund"; sourceId: string; number: string;
    businessDate: string; branchName: string; change: string; balance: string }[] };
```

`balance` is `owed − credit`; a negative balance means the business owes the customer. A branch user sees only their branches' amounts.

## 5. Payments

| Command | Arguments | Returns | Permission |
|---|---|---|---|
| `record_payment` | `requestId, input: PaymentInput` | `Payment` | `payment.receive` |
| `get_payment` | `id` | `Payment` | `payment.receive` or `sale.view` |
| `reverse_payment` | `id, reason` | `Payment` | `payment.reverse` |
| `apply_customer_credit` | `requestId, input: { saleId, amount }` | what the sale still owes, as text | `payment.allocate` |
| `refund_customer_credit` | `requestId, input: { customerId, branchId, amount, tender, reason }` | `Payment` | `refund.issue` |

```ts
type PaymentInput = { customerId: string; branchId: string; amount: string; tender: Tender; note?: string | null;
  allocations?: { saleId: string; amount: string }[] | null };  // null: oldest unpaid sale first
type Payment = { id: string; number: string; direction: "in" | "out"; method: string; reference: string; note: string;
  amount: string; currency: string; branchId: string; branchName: string; customerId: string | null; customerName: string | null;
  saleReturnId: string | null; businessDate: string; createdByName: string;
  isReversed: boolean; reversalReason: string | null; reversedByName: string | null;
  allocations: { saleId: string; saleNumber: string; amount: string }[]; canReverse: boolean };
```

- A payment cannot exceed what the customer owes at that branch. Given `allocations` must add up to `amount`.
- A reference already used with the same method is a `conflict`. If the user confirms it is a different payment, send again with `allowRepeatedReference: true`. The same `requestId` is fine.

## 6. Returns

| Command | Arguments | Returns | Permission |
|---|---|---|---|
| `preview_return` | `input: ReturnInput` | `ReturnPreview` | `return.create` |
| `post_return` | `requestId, input: ReturnInput` | `SaleReturn` | `return.create`, and `refund.issue` for a refund |
| `get_return` | `id` | `SaleReturn` | `return.create` or `sale.view` |

```ts
type ReturnInput = { saleId: string; reason: string; refund?: Tender | null;
  lines: { saleLineId: string; quantity: string; inBaseUnits?: boolean; disposition: "restock" | "damaged"; note?: string | null }[] };
type ReturnPreview = { currency: string; total: string; reducesDebt: string; refundable: string; mustRefund: boolean };
type SaleReturn = { id: string; number: string; saleId: string; saleNumber: string; branchId: string; customerName: string | null;
  reason: string; currency: string; total: string; reducedDebt: string; businessDate: string; createdByName: string;
  lines: { saleLineId: string; sku: string; productName: string; quantity: string; baseUnit: string; disposition: string; note: string; value: string }[];
  refund: Payment | null };
```

Call `preview_return` first:
- `refundable` is `"0"`: send no `refund`. The return only reduces the debt.
- `mustRefund` is true: a walk-in customer paid, so `refund` is required.
- Otherwise the user chooses between `refund` and keeping the value as customer credit.

## 7. Existing commands to reuse

`my_permissions` (what to show), `product_options` (product and unit search), `applicable_price`, `list_locations`, `list_branches` and `search_audit` (categories `customers`, `sales`, `payments`, `returns`). Sales and returns already appear in `list_movements`.

`list_locations` needs a warehouse or stock permission. Cashiers have neither by default, but they complete drafts, which already carry a location.

## 8. Opening debts, barcodes and import

- What a customer owed before the program was used is a `customer_opening`, not a sale. Payments and credits settle it; it counts for the credit limit and the age of debts; no sales report includes it. The view `customer_debt` lists everything customers owe. One entered by mistake can be removed, as a reversal, while nothing was settled on it.
- A supplier's opening debt is a `supplier_invoice` with `is_opening = 1`, left out of purchase reports.
- `set_product_barcode` gives one code to one pack of one product. The same code cannot be on two.
- `import_list` first answers with a preview and saves nothing. It saves all rows in one transaction, or none. It adds records and never changes ones that exist.
