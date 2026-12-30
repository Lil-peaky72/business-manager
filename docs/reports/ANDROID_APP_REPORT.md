# The phone app: report

**Date:** 2026-12-30. **Branch:** `feat/android`. **Not merged, not published.**

## Delivered

- Business Manager as an Android app (APK) for 64-bit and 32-bit phones with Android 7 or newer. The same Rust code, database, rules and licence as on Windows.
- Screens that fit a phone, in English and Kiswahili: a menu at the bottom, tables as cards, larger buttons.
- The database key in the Android Keystore; sharing of backups, reports and downloads; choosing files; printing; help by WhatsApp and email; a message when a new version is published.
- The publishing recipe also prepares the phone app when its key is among the repository's secrets.
- [How it works, its protections and its limits](../architecture/ANDROID.md).

## Tested

| What | Where | Result |
|---|---|---|
| All screens at phone size, in both languages | Browser with practice data | Looked at one by one |
| Phone behaviour of backups, download, updates, printing, texts and tables | `src/phone.test.tsx` | 6 tests |
| Finding a published phone app, and refusing one from elsewhere | `src-tauri/src/published.rs` | 1 test |
| Registering, selling, printing, backup, restoring it from the phone's files, closing, back button, lost signal, locked file, Kiswahili, WhatsApp | Emulated phone, Android 14, in GitHub Actions | See the check `android` of the pull request |

## Found and repaired by the emulated phone

1. Android opened the window again when the SIM card's signal came or went, so a sale being typed was lost. The page now stays open.
2. After a window was opened again, the page lay under the clock and the back button closed the app.
3. The signs beside the clock were dark on dark green.
4. Empty date fields showed nothing.

## Not tested

A real phone, small receipt printers, slow or old phones, and joining a branch through the central service from a phone: the service runs nowhere yet.

## Decisions for the owner

- **D-36:** where the central service runs. Without it, a phone does not share records with the shop's computer.
- Adding `ANDROID_KEY` and `ANDROID_KEY_PASSWORD` to the repository's secrets, so that a release holds the phone app.
