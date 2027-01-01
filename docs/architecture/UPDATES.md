# Updates

**Status:** Implemented in version 0.3.0. Nothing is published yet. Decided by the owner on 2026-12-30.

## What people see

1. About 20 seconds after the program opens, and every 6 hours while it is open, it looks for a newer version. Without internet it stays quiet and tries again after 30 minutes.
2. A line says that a version is ready: **Later** (asks again tomorrow) or **Update now**. Anyone at the computer may choose; it is also there on the sign-in page, when a licence has ended, and when the program cannot open the records, because a new version may repair that.
3. **Update now** shows what is new. After a second press the program downloads the version, copies the records, closes, installs and opens again. They sign in as before.

Nothing is downloaded before someone agrees. Help has **Check now** for someone who does not want to wait.

## What protects the customer

| Risk | Protection |
|---|---|
| Someone else publishes a false version | Every version is signed with the developer's update key. The program holds only the public key and refuses anything else |
| An old version is offered as a new one | The signature also holds the version number (`requireSignedVersion`), and an older version is never installed |
| The new version damages the records | A checked copy is kept first, in `before-update` in the data folder, under the same key. The last two stay. If the copy fails, nothing is installed. If the new version changes the structure of the records, it makes one more copy before that |
| The internet stops during the download | Nothing was changed. The person can try again |
| A sale is being saved | Rust waits for it, closes the file, and only then starts the installer |

On a phone Android installs the app itself: the program finds the version, copies the records and opens the download, and Android refuses a file that another key signed. [The phone app](ANDROID.md).

The installer does not touch the data folder: records, keys and the licence stay.

The program asks GitHub for one small file. It sends nothing about the business; as with any website, GitHub sees the internet address of the computer.

## Publishing a version

1. Raise the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` (and the Licence Manager's), and write [`release-notes.json`](../../release-notes.json) in both languages. A test compares them.
2. Merge to `main`. The workflow [`release`](../../.github/workflows/release.yml) builds and signs it and prepares a **draft** under Releases:

| File | For |
|---|---|
| `Business-Manager-<version>-setup.exe` | New customers. Holds everything, also the part of Windows that shows pages |
| `Business-Manager-<version>-update.exe` | The program itself, for customers who already have it. About 9 MB instead of 307 MB |
| `latest.json` | What customers' programs read |
| `Business-Manager-<version>.apk` | Android phones, new and old customers. |

3. When the checks on `main` are green, the developer opens the draft and presses **Publish release**. Only then do customers see it. To stop offering a version, delete the release; computers that already installed it keep it.

**Without secrets on GitHub:** the workflow [`desktop`](../../.github/workflows/desktop.yml) builds the same Windows files with an empty place for the notice channel. On a computer that has the keys, [`scripts/finish-release.sh`](../../scripts/finish-release.sh) fills them in, signs the update, and writes `latest.json` and the notes. The files are then added to a draft by hand. [`update check`](../../.github/workflows/update-check.yml) signs its update in this way.

Secrets that the workflow `release` needs: `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `BM_NOTICE_CHANNEL`, `ANDROID_KEY` and `ANDROID_KEY_PASSWORD`. Without the first one it prepares nothing and says so. With it, all five are tried first, and a wrong one is named within a minute. An empty line at the end of a pasted value does no harm. [Steps for the developer](../../licence-manager/README.md#publishing-a-new-version-free).

## Limits

- **Losing the update key** means that installed programs can never update by themselves again. Every customer would have to install one version by hand. Keep a copy on another drive.
- **The repository must stay public.** If it becomes private, programs find no new versions until it is public again.
- Versions before 0.3.0 cannot update by themselves. Their users install 0.3.0 once by hand.
- The installers are not signed for Windows itself, so Windows may warn at the first installation. That needs a paid certificate, which was not approved.
- The Licence Manager does not update by itself.

## How it is tested

- `src-tauri/tests/updates.rs`: finding a version, a false file, an old file offered as new, no version, no internet, and the copy before installing.
- [`update check`](../../.github/workflows/update-check.yml): on a real Windows computer, installs this version, makes a business, presses **Update now**, and looks whether the later version opened by itself with the business, its product and the copy.
