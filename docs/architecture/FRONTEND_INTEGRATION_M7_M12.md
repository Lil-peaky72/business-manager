# Frontend Integration (Milestones 7 to 12)

**Status:** Every command below has a screen now; this is their reference. Keep the approved green-and-gold interface and [layout](../product/APP_LAYOUT.md).

## 1. Rules for every screen

- Errors arrive as `{ code, message, field }`. Show `message`; put it beside the input named by `field`.
- `code`: `licence_ended`, `not_authenticated`, `permission_denied`, `not_found`, `invalid`, `conflict`, `insufficient_stock`, `unavailable`, `storage`.
- Money and quantities are text both ways. Never calculate a total, balance or limit in the webview; show what the backend returns.
- Create `requestId` once when a form opens and keep it for every retry of that form.
- Send the `version` received with a record. On `conflict`, reload and show the change.
- Hide actions with `my_permissions`, but expect a refusal: the backend decides.
- Never send a business, user or device id.

## 2. Milestone 7: suppliers and purchasing

| Screen | Commands |
|---|---|
| Suppliers | `list_suppliers`, `get_supplier`, `create_supplier`, `update_supplier`, `set_supplier_active`, `save_supplier_contact`, `supplier_statement` |
| Purchase orders | `list_purchase_orders`, `get_purchase_order`, `save_purchase_order`, `approve_purchase_order`, `end_purchase_order` |
| Deliveries | `list_goods_receipts`, `get_goods_receipt`, `receive_goods`, `reverse_goods_receipt` |
| Invoices | `list_supplier_invoices`, `get_supplier_invoice`, `record_supplier_invoice`, `reverse_supplier_invoice` |
| Payments and credits | `list_supplier_payments`, `get_supplier_payment`, `pay_supplier`, `reverse_supplier_payment`, `list_supplier_credits`, `record_supplier_credit`, `apply_supplier_credit`, `receive_supplier_refund` |
| Returns | `list_supplier_returns`, `get_supplier_return`, `return_to_supplier` |

Costs are `null` for users without `cost.view`; show a dash, not zero. Alerts: `purchase_approvals`, `supplier_bills_overdue`.

## 3. Milestone 8: money

| Screen | Commands |
|---|---|
| Accounts | `list_money_accounts`, `save_money_account`, `set_money_account_active`, `list_money_movements`, `cash_position` |
| Expenses and other records | `list_expense_categories`, `save_expense_category`, `list_money_records`, `record_money`, `decide_expense`, `reverse_money_record` |
| Shifts and counts | `open_cash_shift`, `submit_money_count`, `decide_money_count`, `list_money_counts` |

- Ask for each account's opening balance once, before the first refund or expense. Until then a cash account may refuse to pay out.
- Sale, payment and refund forms may send `accountId` in `tender`; without it the usual account is used.
- During a count, show the expected amount only after the counted amount was entered.
- Alerts: `expense_approvals`, `cash_differences`.

## 4. Milestone 9: reports

`available_reports`, `run_report`, `export_report`. One table component serves all 17 kinds: translate `kind`, column `key` and `notes`; align by column `type`; open `link` on a click. Show notes beside the figures, above all `estimated_average_cost` and `cost_incomplete`. Before saving an export, say that the file is not encrypted.

## 5. Milestone 10: computers and sync

| Screen | Commands |
|---|---|
| Status | `sync_status` (`local_only`, `synced`, `pending`, `failed`, `conflict`, `recovering`, `revoked`), `sync_now` |
| Connect | `connect_service`, `open_branch`, `invite_person`, `list_computers`, `disconnect_computer`, `join_service`, `sign_in_place`, `accept_invitation` |
| First start of another branch's computer | `join_service`, beside "Create a business" and "Restore a backup" |
| Conflicts | `list_sync_conflicts`, `resolve_sync_conflict` with `keep` = `mine` or `theirs` |
| After a restore | `catch_up_after_restore`, then `finish_restore` with a note |

Show both versions of a conflict side by side, and the time of the last exchange beside any figure from other branches. Show the invitation code once.

## 6. Milestone 11: licence

`licence_status`, `licence_request`, `import_licence`, `fetch_licence`, `licence_notice` (before anything else after sign-in), `licence_notice_seen`. When `closed`, only the [way out](LICENSING_CONTRACT.md) is shown.

`support_contact` gives the developer's email and phone, and needs no sign-in. `open_support` opens WhatsApp or the email program with a message; Rust builds the address.

## 7. Milestone 12: backup and recovery

| Screen | Commands |
|---|---|
| Recovery code | `new_recovery_code`, then `confirm_recovery_code` with the code typed back |
| Backup settings | `backup_status`, `set_backup_settings`, `back_up_now` |
| Restore | `inspect_backup`, confirm, `restore_backup` |
| Security | `change_database_key`, `export_all_records` |
| Sign-in | "Forgot password": `reset_owner_password` |

- Show the code once, in groups of four, with **Print** and a plain warning: *without this code and this computer, nobody can open your backups.* Never put it in storage, logs or the clipboard by default.
- Restore must also be reachable **before sign-in**, and from the screen shown when the records cannot be opened.
- Before restoring, show `businessName`, `completeUntil` and the counts, and say that later work is not in the backup.
- After `restore_backup`, `change_database_key` and `reset_owner_password` everyone is signed out: go to the sign-in screen.
- Folder and file choice needs a picker. The commands take a path; adding Tauri's dialog plugin needs a new permission in `capabilities` and a review.
- Alert: `backup_due` (owner only). Warn when `sameDrive` is `true`.
- Update the answer "How do I back up?" in Help once these screens exist.
