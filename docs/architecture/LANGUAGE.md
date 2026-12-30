# Language: English and Kiswahili

**Status:** Implemented in version 0.3.0. The Licence Manager stays in English.

## What people see

- The language is chosen on the sign-in page, or from the person's own menu at the top right.
- It is kept for the computer, and for each person on that computer. What is chosen before signing in becomes the language of the person who signs in next.
- Changing it opens the window afresh. The person stays signed in; a form that is not saved starts again.
- Translated: every screen, form, warning, error, licence notice, printed page and receipt; also the built-in roles, permissions, reports, history actions and the names of the first three money accounts.
- Never translated: what the business typed (products, customers, reasons, its own roles and accounts), amounts, record numbers, the values in the details of a history event, and the headings inside Excel files, so that a file works the same for everyone.

## How it works

| File | Holds |
|---|---|
| `src/i18n.ts` | The chosen language and four functions |
| `src/words/sw.ts` | Every text of the screens. The English text is the key |
| `src/words/messages.ts` | What Rust says: checks, refusals, reports, permissions, roles |

| Function | Use |
|---|---|
| `t("Saved {0}.", name)` | Any text in a screen. Always a plain string, so the test can find it |
| `tx("Send to {0}.", <strong>…</strong>)` | The same, with an element inside |
| `say(message)` | A sentence that came from Rust, which speaks English |
| `word(name)` | A word the program itself stored, such as a role. A name that the business typed is not found and stays as it is |

A word with two meanings gets the common one in `sw.ts` and the other in `messages.ts`, for example *Open*: `t("Open")` is the button *Fungua*, `word("Open")` is the state *Imefunguliwa*.

## Adding or changing a text

1. Change the English in the screen, and the same key in `sw.ts`. For a new sentence in Rust, add it to `messages.ts`, with `{0}`, `{1}` for its values.
2. Run `npm test`. `src/words/words.test.ts` fails when a screen, a Rust sentence, a permission or a report has no Kiswahili, when a value is lost, or when an old text is left over.

A text without Kiswahili is shown in English; it never breaks a screen.

## Terms

| English | Kiswahili |
|---|---|
| Stock, inventory | Stoki, stoo |
| Opening stock, opening balance | Stoki ya mwanzo, salio la mwanzo |
| Stock adjustment | Marekebisho ya stoki |
| On credit | Kwa mkopo |
| Customer credit (money they already have with you) | Salio la mteja |
| Reverse | Batilisha |
| Shift | Zamu |
| Delivery | Mzigo |
| Audit history | Historia ya ukaguzi |
| Backup | Nakala rudufu |
| Trial | Majaribio |
| Help and support | Msaada |
