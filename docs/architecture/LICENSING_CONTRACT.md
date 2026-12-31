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
- Looking for an approval only reads one file, and sends nothing about the business. The notices in section 8 are separate.
- The file's name and key come from the business's random id. A visitor can count files, and learns neither who the customers are nor what a licence says.
- The address needs no trust: only the developer's signature counts, and an older licence never replaces a newer one.

## 3. What is built into the app

`{"keys":[{"id","publicKey"}],"address","contact","phone","trialDays"}`. It holds no secret. The Licence Manager shows the whole text under Settings.

| Field | Meaning |
|---|---|
| `keys` | Public keys that are trusted. Empty: licensing is off. There are two since 2026-12-31: the developer set up a second Licence Manager. Remove a key only when no customer's licence was signed with it |
| `address` | Where to look for approvals. `null`: by hand only |
| `contact` | The developer's email, shown to customers for help and when a trial or licence ends |
| `phone` | The developer's phone with WhatsApp, shown in the same places. May be left out |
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
| Last 30 days before closing (the first day and the last 7 of a trial) | Open, with a notice once a day for each person. The owner's notice offers **Download my information** and shows how to reach help and support |
| Trial over, licence ended (after the days allowed), paused, withdrawn | Closed |

At the end of a trial the owner sees the developer's phone and email. **Open WhatsApp** and **Write an email** start a message that already holds the licence request, so the developer can approve it at once. Rust builds these addresses from what is built into the app; a screen cannot open any other address.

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

## 8. Notices to the developer

The app tells the developer's phone that a business uses it, through [ntfy](https://ntfy.sh). Decided by the owner on 2026-12-30.

| When | What it says |
|---|---|
| The first time the app is online after a business is set up | Started, with the licence request |
| Once, when a trial ends | Trial ended, with the licence request |
| Every 7 days while the app is open for work | Still in use |

- **What a notice holds:** business name, the first eight characters of the computer's number, app version, and until when it works. The first two kinds add the `BMR1` request of section 4. **Never a record, an amount, or a person's name.** `usage.rs` decides this, and a test compares the whole text.
- **The customer is told** when they set up the business, on the licence page and under Help.
- **Nothing depends on it.** Without internet, or when ntfy is down, the app works as usual and tries again after 15 minutes. A notice that arrived is not sent twice.
- **The channel** comes from the GitHub Actions secret `BM_NOTICE_CHANNEL` when the installer is built. It is not in the source code. A build without it, such as a fork or a developer's own, sends nothing and does not say that it does.
- **Limits.** ntfy's free channels have no password: the name is the only protection. Someone who takes an installed app apart can find it, read notices from the last hours, and send false ones. So a notice is a hint and never an approval: the licence still needs the developer's decision, and a request is checked by its signature. To change the channel, change the secret and publish a new version.
- ntfy is run by a third party, which sees the text of a notice and keeps it for some hours.
