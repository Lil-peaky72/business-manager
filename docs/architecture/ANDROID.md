# Business Manager on Android phones

**Status:** Built and used on an emulated phone in GitHub Actions. Not published. Asked for by the owner on 2026-12-30.

## What it is

The same program as on Windows: the same Rust code, the same encrypted database, the same rules, permissions and licence. The screens change only when they are narrower than 720 px. There is no second copy of any business rule.

| On Windows | On a phone |
|---|---|
| Menu at the side | Four pages and **More** at the bottom |
| Tables | Each row is a card with the headings beside the figures |
| Database key locked by Windows (DPAPI) | Locked by the Android Keystore (AES-GCM). It cannot be copied out of the phone |
| Files are saved where the person chooses | The file is offered to WhatsApp, Drive, email or another app |
| Backups go to a USB drive or folder | Backups are made in the app's own folder, then **Send a copy** |
| Windows prints | The phone's print window |
| Updates install themselves | The app says that a version is ready and opens the download. Android asks before it installs |
| A window that is already open comes forward | Android does this |

It needs Android 7 or newer, with *Android System WebView* or Chrome kept up to date by Google Play.

## A phone in another branch

A phone keeps its own records, like any other computer. Two devices of one business exchange records only through the [central service](SYNC_CONTRACT.md) that the customer makes. Without it, a phone works alone.

With the service, every branch sees the same products, prices, customers, suppliers and staff. **Stock, sales, payments and cash stay with their own branch:** they are sent to the service, which adds them up for the owner on the first computer, under **Reports, All branches**. No branch sees the figures of another. There is one device for each branch, so a phone cannot be a second till of the main shop.

A phone joins like a computer. **Business Settings, Branches, Add a branch** on the first computer makes the branch, its manager and an invitation that works once. On its first screen the phone chooses **Join my business** and pastes the message, and the manager chooses a password. The employees of the branch sign in on the same phone. See [Owner, branches and employees](BRANCHES_AND_STAFF.md). A phone counts as one computer in the licence, so the vendor adds it with **Add this computer**.

`scripts/try-joining.mjs` checks this on every pull request: on an emulated phone a manager joins a shop through the service on a local Supabase and adds a seller, who signs in and sells, and the owner sees it.

## How it is built

- `src-tauri/crates/phone`: a small Tauri plugin in Kotlin. It holds the key, shares, picks, prints, opens addresses, and keeps the page clear of the clock and the keyboard. Only Rust calls it; the page has no permission for it.
- `src-tauri/src/places_phone.rs` and `updates_phone.rs` take the place of the desktop files with the same commands.
- `src/phone.ts` and `src/phone.css`: what differs in the screens. `t()` says *phone* where the texts say *this computer*.
- `src-tauri/tauri.android.conf.json`: the name of the app for Android, `com.businessmanager.mobile`. **Never change it:** Android would treat the app as another one, with no records.
- `scripts/android-project.sh` makes the Android project in `src-tauri/gen`, which is not kept in the repository. It also tells Android not to close the open page when the SIM card's signal, the text size or the keyboard changes: without that, a sale being typed was lost when the signal went.

## Signing

Android installs a new version over an old one only if the same key signed both. **If the key is lost, customers must remove the app, and their records with it, before they can install a new version.** The developer keeps the key file and its password on two drives. For publishing, both are secrets of this repository: `ANDROID_KEY` (the file as base64) and `ANDROID_KEY_PASSWORD`.

**Without the secrets:** the check `android` builds the app with an empty place for the notice channel and no signature. [`scripts/sign-phone-app.sh`](../../scripts/sign-phone-app.sh) writes the channel into it and signs it on the developer's own computer. An app whose place was not filled in sends no notices.

## What protects the records

- The database file cannot be read without the key in the Android Keystore. Another app cannot reach the app's folder.
- Android's own cloud copy is off (`allowBackup=false`): it would copy the file without its key, which nobody could open.
- Removing the app removes the records. A backup that left the phone, with the recovery code, brings them back on another phone or on a computer.
- A downloaded Excel file is not locked. The app says so.

## How it is tested

[`android`](../../.github/workflows/android.yml) builds the app for ordinary phones, and a trial build for an emulated phone. [`try-phone.mjs`](../../scripts/try-phone.mjs) then uses it by the same buttons a person presses: registers a business, sells and prints without internet, loses the signal while a page is open, lets Android close the window and opens it again, presses the phone's back button, makes a backup and opens it with its code, closes the app and finds the sale again, restores the backup from the phone's files, looks whether the file is locked, changes to Kiswahili, opens WhatsApp for help, and sends the vendor's notice through ntfy to a channel of its own. It keeps pictures of every step.

## Limits

- Not tried yet: a real phone, a Bluetooth or USB receipt printer, and scanning with the camera. A barcode scanner that types works.
- The app is not on Google Play. A phone asks for permission to install it the first time (*Install unknown apps*). A Google Play account costs a fee, which was not approved.
- Automatic backups are made only while the app is open.
- iPhones are not covered.
