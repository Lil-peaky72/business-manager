# Licensing Contract (Milestone 11)

**Status:** Offline licences are implemented and tested. Enforcement is **off** and no policy is built in. The online licensing service is a design only.

Design and open policy: [Licensing architecture](LICENSING_ARCHITECTURE.md), D-17, D-18.

## 1. What exists

| Part | State |
|---|---|
| `crates/business-manager-licensing` | Signs, checks and reads licences; stores imported ones; reports their state |
| `licence` command-line tool | The vendor issues, renews, suspends, resumes and revokes by hand, offline |
| App commands | `licence_status`, `licence_request`, `import_licence` (owner only) |
| Built-in trusted keys | `src-tauri/resources/trust/licence-keys.json`, **empty**. Until the vendor adds a public key, no licence can be imported |

## 2. Formats

```text
BML1.<hex JSON>.<hex Ed25519 signature>     licence, signed by the vendor
BMR1.<hex JSON>.<hex Ed25519 signature>     request, signed by the computer
```

A licence holds: licence id, serial, key id, business id and name, edition, modules, limits (branches, computers, users), computers it is for, standing, issue, start and end dates, refresh date, and grace days. **The grace period is a field of each licence, not a number in the program.**

A request holds: business id and name, computer id, its public key and the app version. Neither holds any business records.

The highest serial counts. An older text of the same licence is refused, so a revocation cannot be undone by importing an earlier one.

## 3. States

`none`, `valid`, `refresh_due`, `grace`, `expired`, `not_started`, `suspended`, `revoked`, `other_computer`.

`limitsWork` in the answer is always `false`: passing a limit or losing a licence is shown and stops nothing. Setting the computer's clock back is reported (`clockSetBack`) and does not lengthen a licence.

**In every state**, reading, reports, export, backup, restore and sending recorded work stay available. No licence state deletes or hides data.

## 4. Vendor procedure

```sh
cargo run --release --manifest-path crates/business-manager-licensing/Cargo.toml -- keygen vendor.key
licence public vendor.key                      # goes into licence-keys.json
licence issue vendor.key register.jsonl request.txt --edition standard --starts 2027-01-01 --ends 2027-12-31 --branches 1 --computers 1
licence renew | suspend | resume | revoke | add-computer | remove-computer | list | show
```

- The private key is sealed with a passphrase of at least 16 characters. It is never in the repository, the app or a server that customers reach.
- Keep one offline copy of the key, apart from its passphrase. If both are lost, no licence can be renewed until a new app version trusts a new key.
- **Changing keys:** make a new key, ship a version that trusts both, issue with the new one, and drop the old one after its last licence ended.
- `register.jsonl` records what was issued, when and why. Back it up.

## 5. Online licensing service and vendor control centre (design only)

Not built, because hosting, sign-in for vendor staff and policy are not approved.

| Endpoint | Purpose |
|---|---|
| `POST /v1/licences/refresh` | A signed request from a computer; the answer is the newest licence text, unchanged from the offline format |
| `POST /v1/activations` | Redeem a one-time activation code for a computer |
| Vendor side, separate address and sign-in | Issue, renew, suspend, revoke, register changes with a reason |

Rules it must keep: its own database, with no link to the synchronization database; no business records; two-person approval or at least an audit for signing; the signing key in an offline or hardware signer; the app keeps working when the service is down.

## 6. Limits of protection

The app can be changed by someone determined, and the source is public. This design keeps honest customers working; it is not strong copy protection.
