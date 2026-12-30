# Version 0.3.0: Kiswahili, help and support, notices to the developer

**Date:** 2026-12-30 · **Status:** Ready for the owner to check the Kiswahili words. Not merged.

## What the owner asked for, and what was built

| Asked | Built |
|---|---|
| A choice of language | English and Kiswahili, on the sign-in page and in each person's own menu. [How it works](../architecture/LANGUAGE.md) |
| A notification that someone is using the app | A notice on the developer's phone through ntfy (free): when a business starts, when its trial ends, and once a week while in use. [What it holds, and its limits](../architecture/LICENSING_CONTRACT.md#8-notices-to-the-developer) |
| After the 14 days, contact help and support | On the first day, daily in the last week, and when the trial has ended, the owner sees the phone and email. **Open WhatsApp** and **Write an email** start a message that holds the licence request |

Also: the phone can be changed in the Licence Manager's settings, and Help shows how to reach support at any time.

## Decisions to know about

- **The customer is told about the notices**, in the program itself. A notice holds no record, amount or person's name.
- **Rust still speaks English.** The screens translate its sentences. A sentence that has no Kiswahili is shown in English instead of failing.
- **The headings in Excel files stay English**, so an example file works for everyone.
- **The trial stays 14 days.**

## Checks

| Check | Result |
|---|---|
| Frontend tests | 82 passed. Four of them fail when a screen, a Rust sentence, a permission or a report has no Kiswahili |
| Rust tests of the parts that changed (desktop app, licences, register, Licence Manager) | All passed |
| Every page, form and record opened in Kiswahili in a real browser, on a filled database | 207 buttons pressed. The English that was found was translated; what is left was typed by the business |
| Window sizes 1672, 1366, 1280 and 1024 wide | Words that did not fit were shortened |
| First day and end of the trial, with the date moved forward | Notice, closed page and staff page shown as described |

## Not checked here

- **A real notice through ntfy.** The test uses a server on the same computer, because ntfy cannot be reached from the build environment.
- **WhatsApp and the email program opening on Windows.**
- **The Kiswahili by a native speaker.** The owner does this before release.

## Needed from the owner

1. Read the Kiswahili words.
2. Add the secret `BM_NOTICE_CHANNEL` on GitHub and follow the same channel in the ntfy app ([steps](../../licence-manager/README.md#notices-on-your-phone-free)). Installers built before that send no notices.
