# Screens, Staff Sign-in, Stock Cost and Licence Manager

**Date:** 2026-12-30. Follows the [report on milestones 7 to 12](M7_M12_ENGINEERING_REPORT.md).

## 1. The owner's four decisions

| Decision | Built |
|---|---|
| The customer adds staff and gives roles | Employees, *Let sign in*: username, temporary password, roles for all branches or one. Staff choose their own password first |
| FIFO or moving average | Business Settings, *Stock cost*. Only the owner can change it; each change is audited |
| The customer controls everything, including customer records | The central service is the customer's own (D-29). The developer sees a business name, its computers and its licence |
| Last month: a daily notice to download, then closing | One notice a day for each person. The owner downloads everything from it. After the end only the way out stays open |

## 2. Screens added

Purchasing (orders, deliveries, invoices, payments and credits, suppliers), Cash & Expenses (accounts, expenses, shifts and counts, movements), all 17 reports, stock cost, backup and recovery, computers, licence, staff sign-in, set-up choices, forgotten password, lock, closed licence. All follow the approved picture; see [Application layout](../product/APP_LAYOUT.md).

## 3. For the developer

A separate [Licence Manager](../../licence-manager/README.md): approve, renew, pause, resume, withdraw, limits, computers, a message to the customer, history. Approvals travel by themselves through a free public address, or as text. See the [licensing contract](../architecture/LICENSING_CONTRACT.md).

## 4. Improvements added

| Improvement | Why |
|---|---|
| Reorder level for a product, a *To buy again* list and an alert | Fewer empty shelves |
| Printing of sales, orders, statements and reports | Paper for customers, suppliers and the accountant. It says it is not a fiscal document |
| Reports with readable headings, saved for Excel; periods by name | Files can be used as they are |
| Lock after 15 minutes that keeps the open form | A shared counter computer is not left open, and no typing is lost |
| Reminder until backups are set up | A lost computer is the largest risk |
| Suppliers in the search; role names instead of "Staff"; quick actions that fit the role | Faster daily work |

## 5. Defects found and corrected

- A wrong password showed only "The operation could not be completed".
- After 15 minutes the session ended in Rust while the screen looked open, and every action failed without a reason.
- Reports saved for Excel began with a doubled invisible mark.
- The list of supplier payments did not say which invoices they paid.

## 6. How it was checked

- Automated tests of every crate, both programs over the real command layer, the central service with PostgreSQL, and the screens.
- Both programs were used together in a browser with the real Rust code behind them: a trading day, backup and restore, password reset, staff sign-in, and a licence from request to pause and renewal.
- Each page was compared with the picture at 1672×941 and looked at in smaller windows.

**Not checked by a person on Windows:** the dialogs for choosing folders and files, printing to a real printer, and sending through the real GitHub.

## 7. Before giving it to customers

1. Set up the Licence Manager and build its text into the app. Until then no licence is asked for.
2. Choose the trial days (D-32) and usual licence length.
3. Buy a code signing certificate, or accept the Windows warning.
4. Do the [recovery drill](../architecture/BACKUP_AND_RECOVERY.md) on two computers.
