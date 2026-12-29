# Business Manager — Database Design

**Status:** Proposed logical model for owner review. Column lists are essential fields, not final DDL.

## 1. Conventions

| Topic | Rule |
|---|---|
| Keys | `id` UUIDv7, generated where the record is created. Primary key is `id` unless stated |
| Foreign keys | Each `<table>_id` column references that table by `(business_id, <table>_id)`; `user_id`, `opened_by`, `closed_by`, `approved_by`, `actor` reference `app_user`; `from_location`, `to_location` reference `location`; delete is restricted |
| Tenant | Every tenant table has `business_id`; unique `(business_id, id)`; all foreign keys are composite and include `business_id` |
| Money | `*_minor` signed 64-bit integer; `currency` char(3) on documents; exponent fixed per currency (TZS per D-01). Sent as strings in JSON |
| Quantity | `qty_base` signed 64-bit integer in the product's base unit times 10^`qty_scale` |
| Conversion | `factor_num`, `factor_den` positive integers; a result that is not exact at `qty_scale` is rejected |
| Rates | Basis points as integers |
| Rounding | Half-up to the cent, once per line. Decided (D-10) |
| Time | `occurred_at` (UTC, device clock), `received_at` (server), `business_date` (local, fixed at posting) |
| Floating point | Not used for money, quantity or rates |
| SQLite | `STRICT` tables, `foreign_keys=ON`, `journal_mode=WAL`, `synchronous=FULL` |
| PostgreSQL | `uuid`, `bigint`, `timestamptz`, `numeric` only for aggregates that could overflow |

**Document header** (shared columns of posted documents): `business_id, branch_id, device_id, user_id, status(draft|posted), doc_number, occurred_at, business_date, currency, reverses_id, reason`.

## 2. Organization and access

```mermaid
erDiagram
  BUSINESS ||--o{ BRANCH : has
  BRANCH ||--o{ LOCATION : has
  BRANCH ||--o{ REGISTER : has
  BUSINESS ||--o{ APP_USER : employs
  BUSINESS ||--o{ ROLE : defines
  APP_USER ||--o{ USER_ROLE : holds
  ROLE ||--o{ USER_ROLE : assigned
  ROLE ||--o{ ROLE_PERMISSION : grants
  BUSINESS ||--o{ DEVICE : registers
  BRANCH ||--o{ DEVICE : hosts
```

| Table | Key columns | Constraints |
|---|---|---|
| `business` | name, contacts, currency, time_zone, locale, status(provisioning/active), owner_user_id (nullable only while provisioning) | active business must have an active member as owner |
| `branch` | name, code, active | unique `(business_id, code)` |
| `location` | branch_id, kind(warehouse/shopfloor), name | unique `(business_id, branch_id, name)`; belongs to one branch |
| `register` | branch_id, name, method(cash/bank/mobile) | unique `(business_id, branch_id, name)` |
| `app_user` | login, display_name, password_hash, status | unique `(business_id, login)`; never deleted or reused |
| `role` | name, system_flag | unique `(business_id, name)` |
| `role_permission` | role_id, permission_code | primary key `(role_id, permission_code)`; codes ship with the app |
| `user_role` | user_id, role_id, scope_branch_id (null = all) | unique on the three |
| `device` | branch_id, kind(hub/terminal), public_key, number_prefix, epoch, status | unique `(business_id, number_prefix)` |

The **owner** is `business.owner_user_id`, not a separate user table. **Employees** are `app_user` rows; HR data is out of scope.

**Bootstrap transaction:** create the business in `provisioning` state with `owner_user_id = NULL`; create the initial `app_user` row with that `business_id`; create the default owner role and its `user_role` assignment; set `business.owner_user_id` to the new user and transition the business to `active`; commit all steps atomically. The owner reference is a composite `(business_id, owner_user_id)` foreign key to `app_user(business_id, id)`, deferred until commit where supported. A database trigger rejects any transition to `active` unless the referenced user exists, is active and belongs to the same business. Provisioning rows are never exposed to normal application queries. A failed bootstrap rolls back the whole transaction; no orphaned active business or owner is permitted.

## 3. Catalogue and prices

```mermaid
erDiagram
  CATEGORY ||--o{ PRODUCT : groups
  PRODUCT ||--o{ PRODUCT_UNIT : sold_in
  UNIT ||--o{ PRODUCT_UNIT : names
  PRODUCT ||--o{ PRICE : priced
  PRODUCT_UNIT ||--o{ PRICE : per
```

| Table | Key columns | Constraints |
|---|---|---|
| `category` | name, parent_id | unique `(business_id, parent_id, name)`, with a partial index for roots |
| `product` | sku, name, category_id, base_unit_id, qty_scale, stock_policy, active, version | unique `(business_id, lower(sku))`; base unit and scale locked after first movement |
| `unit` | name, symbol | unique `(business_id, name)` |
| `product_unit` | product_id, unit_id, factor_num, factor_den, for_sale, for_purchase, active | factors > 0; a used factor is never edited, a new row replaces it |
| `price` | product_unit_id, min_qty, unit_price_minor, valid_from, valid_to | price >= 0, min_qty > 0; no overlapping periods for the same unit and tier |

Customer-specific price lists are not modelled (D-08).

## 4. Inventory

| Table | Key columns | Constraints |
|---|---|---|
| `stock_movement` | location_id, product_id, qty_base, type, source_type, source_id, source_line_id, unit_cost_minor (nullable), header fields | append-only; qty <> 0; unique `(business_id, source_type, source_line_id, type, location_id)` |
| `stock_balance` | location_id, product_id, on_hand_base, last_movement_id | primary key `(business_id, location_id, product_id)`; projection, rebuildable |
| `stock_count` / `stock_count_line` | location, cut_off_at / product, expected, counted, reason | approval recorded before adjustment |
| `stock_adjustment` / `_line` | location, reason, approved_by / product, qty_base | posted only |
| `transfer` / `_line` | from_location, to_location / product, qty_base | from <> to |
| `transfer_receipt` / `_line` | transfer_id / transfer_line_id, qty_received, qty_damaged, discrepancy_reason | dispatch and receipt are separate events |

Movement types: opening, receipt, sale, sale_return, supplier_return, transfer_out, transfer_in, adjustment, reversal. A count posts an adjustment; damage is an adjustment reason or a return disposition.

**Milestone 5 implementation note.** Migration 0004 stores openings, receipts, adjustments and counts in one `stock_document` / `stock_document_line` pair, because they share approval and reversal rules, and names the transfer tables `stock_transfer*`. Unit cost is held on the document line, not on the movement, until D-27 is decided. See [Milestone 5](../product/MILESTONE_5_IMPLEMENTATION.md).

The non-negative check is made by the owning hub inside the posting transaction. It is **not** a database check constraint, because the server must be able to record a physical fact and flag it.

## 5. Sales, payments and returns

```mermaid
erDiagram
  CUSTOMER |o--o{ SALE : buys
  SALE ||--|{ SALE_LINE : contains
  PAYMENT ||--o{ ALLOCATION : split_into
  SALE ||--o{ ALLOCATION : settled_by
  SALE ||--o{ SALE_RETURN : returned_by
  SALE_RETURN ||--|{ SALE_RETURN_LINE : contains
  SALE_LINE ||--o{ SALE_RETURN_LINE : of
  SALE_RETURN ||--o| CREDIT_NOTE : credited_by
  SALE_RETURN ||--o{ PAYMENT : refunded_by
```

| Table | Key columns | Constraints |
|---|---|---|
| `customer` | name, phone, tax_reference, credit_limit_minor (nullable), active, version | walk-in allowed as null customer on fully paid sales (D-09) |
| `sale` | customer_id, subtotal, discount, tax, total (all minor), header | total = sum of lines; unique `(business_id, doc_number)` |
| `sale_line` | product_id, product_unit_id, location_id, qty_unit, qty_base, factor snapshot, unit_price_minor, discount_minor, tax_code snapshot, tax_rate_bp, tax_minor, line_total_minor, unit_cost_minor | immutable once posted |
| `payment` | direction(in/out), party_type, customer_id, supplier_id, register_id, method, amount_minor, external_reference, sale_return_id, header | amount > 0; exactly the party matching party_type; warn on repeated `(method, external_reference)` |
| `allocation` | payment_id or credit_note_id or supplier_credit_id (exactly one); sale_id or supplier_invoice_id or opening_item_id (exactly one); amount_minor | positive amount only; hub rejects over-allocation; immutable after posting |
| `allocation_reversal` | allocation_id, amount_minor, reason, actor, header | positive amount; linked to one original allocation; cumulative reversals cannot exceed the original amount; append-only |
| `sale_return` / `_line` | sale_id, reason / sale_line_id, qty_base, condition, disposition(restock/damaged/quarantine) | cumulative quantity <= sold, checked in transaction |
| `credit_note` | sale_return_id, customer_id, amount_minor, header | posted only |

**Milestone 6 implementation note.** Migration 0005 omits tax columns (D-02), keeps one location per sale, names `credit_note` `customer_credit`, and reverses a whole payment (`payment_reversal`) instead of single allocations. See [Milestone 6](../product/MILESTONE_6_SALES_BACKEND.md).

Paid status is **derived** from net allocations: original allocation amounts less linked `allocation_reversal` amounts. Both amounts are stored as positive integers; no negative allocation rows are permitted. A reversal is a separate immutable record linked to exactly one original allocation, and the hub checks the cumulative reversed amount in the same transaction. A refund is a `payment` with direction out and is not itself an allocation reversal unless the related receivable allocation is separately reversed. A void is a document with `reverses_id` set, unique per reversed document.

## 6. Purchasing and suppliers

| Table | Key columns | Constraints |
|---|---|---|
| `supplier` | name, phone, tax_reference, active, version | |
| `purchase_order` / `_line` | supplier_id, destination / product, unit, qty, expected_cost_minor | PO creates no stock or debt |
| `goods_receipt` / `_line` | supplier_id, purchase_order_id (nullable), location / po_line_id, qty_received, qty_damaged, unit_cost_minor | creates movements |
| `supplier_invoice` / `_line` | supplier_id, supplier_reference, total / receipt_line_id (nullable), qty, amount | warn on repeated `(supplier_id, supplier_reference)` |
| `supplier_return` / `_line` | supplier_id, receipt_id / product, qty | included per D-12 |
| `supplier_credit` | supplier_id, amount_minor | |

Supplier balance is derived: opening items + invoices − allocated payments − credits. No stored balance.

## 7. Cash, expenses and opening balances

| Table | Key columns | Constraints |
|---|---|---|
| `shift` | register_id, opened_by, opening_minor | at most one open per register (partial unique index) |
| `cash_entry` | shift_id, register_id, type, direction, amount_minor, source_type, source_id | append-only; types: opening, sale receipt, refund, supplier payment, expense, transfer, drop, owner drawing, adjustment |
| `shift_close` / `_count` | shift_id, closed_by, approved_by / method, expected_minor, counted_minor, reason | one close per shift; correction is an adjustment |
| `expense` | category text, amount_minor, payee, evidence_note, approved_by, header | posted only |
| `opening_item` | party_type, customer_id or supplier_id, reference, original_date, amount_minor, approved_by | opening debts; scope per D-26 |

Opening stock uses `stock_movement` type opening; opening cash uses `cash_entry` type opening.

## 8. Audit, sync and licensing

| Table | Key columns | Notes |
|---|---|---|
| `audit_log` | seq, actor, action, entity_type, entity_id, device_id, occurred_at, reason, before_json, after_json, prev_hash, hash | append-only, hash-chained per device; no secrets |
| `outbox` | event_id, stream_id, epoch, seq, type, schema_version, payload, payload_hash, signature, state, attempts, next_attempt_at, last_error | unique `(stream_id, epoch, seq)` |
| `inbox` | event_id, origin_stream, epoch, seq, payload_hash, applied_at | primary key `event_id` |
| `command_receipt` | command_id, device_id, user_id, result_ref, request_hash | makes terminal retries safe |
| `sync_cursor` | stream, last_position | |
| `sync_exception` | event_id, kind, detail, state, resolved_by, resolution_event_id | never deletes the event |
| `licence_cache` | signed_blob, verified_at, latest_seen_time | hub only |

Server only: `server_event` (all accepted events), `business_change` (per-business feed with gapless position), `quarantine`.

Licensing service (separate database): `licensed_business`, `licence` (limits, modules, validity, status), `activation` (licence_id, installation_id, public_key, status), `licence_action` (vendor audit). No sales, stock or customer data.

## 9. Immutability

- Drafts are editable. On posting, triggers reject `UPDATE` and `DELETE` on documents, lines, movements, payments, allocations, allocation reversals, cash entries and audit rows.
- In PostgreSQL the application role has no `UPDATE` or `DELETE` grant on those tables.
- Corrections are new linked rows.
- Master data is editable, uses `version` for conflict detection, and is deactivated rather than deleted. Documents snapshot the values they depend on.

## 10. Tenant isolation and branch access

- One SQLite file per business. An installation serves one business.
- Composite foreign keys make a cross-tenant reference impossible.
- PostgreSQL: row-level security **enabled and forced** on every tenant table; the application role is not the table owner and cannot bypass it; the tenant is set per transaction from the authenticated device, never from a request body.
- Branch scope: applied by a single authorization layer to reads, writes, search, export, reports and sync pull. Server policies also filter by permitted branches.
- A branch hub receives only its branch's transactions plus shared master data. Customer balance sharing across branches is **OPEN** (see Decisions).

## 11. Indexes

Every index used by tenant-scoped application queries starts with `business_id`. Global operational indexes are permitted only when they are explicitly justified, contain no tenant data, and cannot bypass tenant authorization. Unique constraints and indexes must preserve tenant scope.

| Query | Index |
|---|---|
| Stock history | movement `(business_id, location_id, product_id, occurred_at)` |
| Sales list | sale `(business_id, branch_id, business_date, id)` |
| Customer statement | sale `(business_id, customer_id, business_date)`; payment `(business_id, customer_id, business_date)` |
| Open amounts | allocation `(business_id, sale_id)`, `(business_id, supplier_invoice_id)`, `(business_id, payment_id)`; allocation reversal `(business_id, allocation_id)` |
| Product search | product `(business_id, lower(sku))`, `(business_id, lower(name))`; full-text only if measured need |
| Outbox | partial on `(business_id, state, next_attempt_at)` for unsent states |
| Audit | `(business_id, entity_type, entity_id)`, `(business_id, actor, occurred_at)` |
| Foreign keys | every referencing column, beginning with `business_id` where the reference is tenant-scoped |

Add others only after measuring with pilot-sized data.

## 12. Migrations

1. Numbered, forward-only SQL files, checksummed, applied in one transaction where the engine allows.
2. Back up, migrate, run `integrity_check` and `foreign_key_check`, reconcile balances, then open.
3. Posted rows are never rewritten; add columns or tables.
4. Events carry `schema_version`; readers upgrade old versions in code and keep the original payload.
5. Server migrations are expand, deploy, then contract.
6. Test each release against a copy of the previous schema with data.

## 13. Table justification

`stock_balance` is the only stored total, kept for speed and checked against the ledger. Debts, paid status and expected cash are derived. Shared header columns are repeated per document table rather than using one generic document table, so that constraints stay specific.
