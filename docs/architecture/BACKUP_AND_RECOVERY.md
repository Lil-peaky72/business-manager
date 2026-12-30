# Backup and Recovery (Milestone 12)

**Status:** Implemented and tested in `crates/business-manager-recovery` and over the desktop commands. Screens: Business Settings, Backup & recovery; and *Restore a backup* on a new computer or when the records do not open.

## 1. Keys

```mermaid
flowchart LR
  C[Recovery code<br/>on paper, owner only] -->|Argon2id| W[sealed recovery key]
  W --> R[Recovery key]
  R -->|seals| B[Key of each backup]
  B --> F[Backup file]
  D[Windows DPAPI] -->|protects| K[Database key]
  K --> L[business.db]
  R -. kept inside .-> L
```

| Key | Made | Kept | Lost means |
|---|---|---|---|
| Database key | Random, new after each restore or key change | `database.key`, protected by Windows for this user | Restore a backup with the recovery code |
| Recovery code | Generated, 160 bits, shown once, typed back before use | Only on the owner's paper | Make a new one while signed in. Earlier backups still need the earlier code |
| Recovery key | Random | Inside the encrypted database, and sealed in every backup | – |
| Backup key | Random for each backup | Sealed in that backup | – |
| Device key | Random for each computer | `device.key`, protected by Windows, never in a backup | A new code from the central service; a licence for the new computer |

The vendor holds none of these. **If the computer and the recovery code are both lost, nobody can open the backups.** The app must say this when the code is shown.

## 2. Backup

1. SQLite's online backup copies the open database under a new random key.
2. The copy is packed into one `.bmbackup` file: a short readable manifest, the sealed keys and the encrypted database. A SHA-256 bound to the sealed key covers the whole file.
3. The finished file is read back from its destination, opened, and its records are checked: file integrity, linked records, stock, customers, suppliers, cash and audit history.
4. Only then is it renamed to its final name and listed.

The manifest shows a business id, time, app version and size. It does not show the business name.

Keeping the last *N* copies removes only files this program made and listed, never fewer than two, and only after a new one was checked. An unplugged drive's files are not counted.

A backup on the same drive as the records is allowed, and `sameDrive` reports it, because losing that drive loses both.

## 3. Restore

| Step | Current records |
|---|---|
| Open the file with the code, check every byte, bring it up to this version, check the records | Untouched |
| Write a complete copy under a new key, protect the key, open it again and check it | Untouched |
| Write a marker, then move the old files to `replaced-…` and the new ones in | Old or new, never neither. The next start finishes an interrupted move |

- The old files are kept, never deleted.
- Document numbers continue under a new prefix (`MAIN` becomes `MAINR2`), so a number printed after the backup is never used for something else.
- A connected computer must catch up with the central service first; see the [sync contract](SYNC_CONTRACT.md).
- **Who may restore:** on a new computer, or when the records cannot be opened, whoever holds the recovery code. While a working business is open, also only its signed-in owner.

## 4. Other tools

- **Change the database key** (`change_database_key`): same safe swap, for when the old key may be known. The old copy stays in `replaced-…` under the old key; remove it once a new backup exists.
- **Reset the owner's password** with the recovery code. It ends open sessions and is audited.
- **Copy before an upgrade:** before a new version changes the structure of an existing database, it writes a checked copy into `before-upgrade`. If that copy cannot be written, nothing is changed.
- **Export all records**: one Excel file with a sheet for each subject, in names, dates and shillings, and beside it a complete copy as CSV files. No passwords or keys. The files are **not** encrypted; the screen must say so.
- **Daily check:** once a day all records are checked on a second, read-only connection, so work goes on. Backups are made the same way. After a good check in the last two days the program starts without repeating the full file check.

## 5. Recovery drill

Do this before real use, and after every change of computer or code:

1. Make a backup to a USB drive.
2. On a second Windows computer, install the program and restore the file with the code from paper.
3. Compare the dashboard, one customer's balance and the cash balance with the first computer.
4. Delete the test copy.

## 6. Tested failures

Wrong code; changed bytes throughout the file; cut and lengthened files; a stop after each of the five file moves; a damaged database that no longer opens; a missing drive; a stranger's file with a similar name; a full trading day restored with all 17 reports identical; the same through the central service from an older backup.

Not tested: a real Windows user change, a real power cut, very large databases, network drives.
