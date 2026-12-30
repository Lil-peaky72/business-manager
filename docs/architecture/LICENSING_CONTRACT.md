# Licensing Contract

**Status:** Implemented and tested. Licensing is **on** from version 0.2.0: `src-tauri/resources/trust/licence-keys.json` holds the developer's public key. The private key is only in the developer's own file.

## 1. Parts

| Part | Role |
|---|---|
| `crates/business-manager-licensing` | Reads and checks licences in the customer's app; decides when it closes |
| `crates/business-manager-vendor` | The developer's register: signing key, customers, approvals, sending |
| [`licence-manager/`](../../licence-manager/README.md) | The developer's own program. Customers never receive it |

## 2. How an approval reaches the customer

```mermaid
sequenceDiagram
  participant C as Customer's app
  participant D as Licence Manager (developer)
  participant P as Public address (GitHub or a folder)
  C->>D: Request text, by WhatsApp or email
  D->>D: Approve: signed licence, recorded in the register
  D->>P: Sealed file with a meaningless name
  C->>P: Looks every 4 hours, or every 15 minutes until approved
  P-->>C: Sealed file
  C->>C: Opens it, checks the signature, stores it
  Note over C,D: Without internet: the developer sends the text, the owner pastes it
```

- Later renewals, pauses and withdrawals need nothing from the customer.
- The app only reads one file. It sends nothing about the business.
- The file's name and key come from the business's random id. A visitor can count files, and learns neither who the customers are nor what a licence says.
- The address needs no trust: only the developer's signature counts, and an older licence never replaces a newer one.

## 3. What is built into the app

`{"keys":[{"id","publicKey"}],"address","contact","trialDays"}`. It holds no secret. The Licence Manager shows the whole text under Settings.

| Field | Meaning |
|---|---|
| `keys` | Public keys that are trusted. Empty: licensing is off |
| `address` | Where to look for approvals. `null`: by hand only |
| `contact` | Shown to customers beside the licence |
| `trialDays` | Days a business works before it is approved. `null`: for ever. Counted from the first start of a version that asks for licences, so an update closes nobody at once |

## 4. Texts

```text
BML1.<hex JSON>.<hex Ed25519 signature>     licence, signed by the developer
BMR1.<hex JSON>.<hex Ed25519 signature>     request, signed by the computer
```

A licence holds: id, serial, key id, business id and name, edition, limits (branches, computers, users), computers, standing, dates, days open after the end, and a message to the customer. A request holds: business id and name, computer id, its public key and the app version. Neither holds business records.

## 5. When the app closes

| Situation | Everyday work |
|---|---|
| Valid; past a limit; used on another computer of the business | Open. The last two are shown |
| Last 30 days before closing (last 7 of a trial) | Open, with a notice once a day for each person. The owner's notice offers **Download my information** |
| Trial over, licence ended (after the days allowed), paused, withdrawn | Closed |

When closed, the owner can still download all records, make and restore backups, send a request and enter a licence. Staff see that they should ask the owner. **No licence state deletes data.** Rust refuses the closed commands with `licence_ended`; the screens only follow.

**None of this needs the internet.** The end date is inside the signed licence, and Rust compares it with the date before every command, also in a program that was never restarted. Dates are counted in UTC, so in Tanzania a licence closes at 3 a.m. after its last day.

A clock that stands still, or is put back every morning, does not stop the licence either: when the program was open for 25 hours without the date moving on, one day is counted. A shop that works 10 hours a day can stretch a licence this way, but not for ever, and all its sales carry the wrong date.

**Must go online (optional, for each customer).** The developer can ask that the program reaches his address at least every 7 to 90 days, so that a pause also reaches someone who stays offline. It is off unless chosen.

- The days are counted from the licence's own signed date or the last genuine answer, whichever is later. Only this business's licence, signed by the developer, counts as an answer.
- An online computer renews this several times a day and never notices. One that is offline is told daily during the last 7 days (half the period, if that is shorter).
- After that it closes and tries every minute. It opens by itself when it connects. The owner can still download all records.
- For a customer without any internet, a new licence text pasted by hand gives a whole new period.
- The Licence Manager refuses the rule without an online address, and refuses to remove the address while a customer has the rule.

Setting the clock back does not reopen the app, and neither does restoring an older backup on the same computer: the newest licence, the start of the trial and the latest day are also kept in `licence.memory`, protected by Windows, outside the records. A new licence repairs a clock that once ran ahead.

## 6. The developer's file

- One file, encrypted with a random key that is sealed with the password and again with a recovery code on paper (Argon2id, XChaCha20-Poly1305).
- Five wrong passwords make the program wait 30 seconds. 15 minutes without use close it.
- Every change writes a new file and keeps the one before. **Keep a copy on another drive:** if the file, or both the password and the code, are lost, no licence can be renewed until a new app version trusts a new key.

## 7. Limits of protection

- A pause reaches a customer only when their computer is online. Without internet, the end date decides, or the online rule below if it was chosen.
- The source is public and the app can be changed by someone determined. This keeps honest customers working; it is not strong copy protection.
- An older backup restored on **another** computer can bring back an earlier licence until that computer is online.
- A new trial starts if someone registers a new, empty business. It has none of their records.
