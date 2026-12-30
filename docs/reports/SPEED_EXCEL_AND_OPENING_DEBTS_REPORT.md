# Speed, Excel, Opening Debts, Barcodes and Licence Key (0.2.0)

**Date:** 2026-12-30. Follows the [screens report](SCREENS_AND_LICENCE_MANAGER_REPORT.md).

## 1. What changed

| Change | Detail |
|---|---|
| Speed | Measured on a test computer with 5,000 sales: saving a sale took 64 ms on average before and 15 ms after; the full check took 5.4 s before and 0.64 s after. With 50,000 sales: saving a sale 32 ms, sales list 10 ms, dashboard 0.7 s, the slowest report 2.8 s, the full check 16 s beside the work |
| Backups and checks beside the work | A second, read-only connection; selling goes on meanwhile |
| Paused licence | An older backup no longer reopens it on the same computer |
| Opening debts | Customers and suppliers, by hand or from Excel |
| Excel download | One workbook with 23 subjects, plus the complete CSV copy. Reports save as Excel or CSV |
| Excel import | Products with prices, packs, barcodes and stock; customers and suppliers with debts. Whole file or nothing, after a preview |
| Barcodes | One code for each pack; scanning on New sale |
| Receipts | 80 mm and 58 mm. They say they are not fiscal receipts |
| Icon | BM, on the program, its installer and the Licence Manager |
| Licence without internet | Tried on the app with no internet and the clock moved forward: it sold until the last paid day, refused at midnight UTC without a restart, stayed closed with the clock put back, and opened again with a pasted renewal. New: a clock that stands still no longer keeps a licence open for ever |
| Must go online | Optional for each customer, off unless chosen: the program warns, then closes until it connects, so a pause also reaches someone who stays offline |
| Opening databases | The encryption library now finishes starting before any database is opened. Before, several opened at the very same moment could be refused |
| Licensing | On: the developer's public key is built in, with a 14-day trial |

## 2. Upgrade

Migration 0013. Records made by 0.1.0 were opened by 0.2.0 in a test: a copy was written to `before-upgrade` first and every check passed. A connected central service must be updated before the computers.

## 3. Known limits

- Import adds records; it never changes ones that exist.
- Stock and profit reports read the whole stock ledger, so they are slower in a business with many years of records.
- Not checked by a person on Windows: the Excel dialogs, a real receipt printer, a real scanner.
