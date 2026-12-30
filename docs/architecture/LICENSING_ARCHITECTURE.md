# Business Manager — Licensing Architecture

**Status:** Early design, kept for its reasons. What is built, and how approvals travel without a licensing server, is in the [licensing contract](LICENSING_CONTRACT.md).

## 1. Authority

The vendor manually issues, renews, suspends and revokes. The licence belongs to the business. The owner manages branches, devices and staff within its limits. The licensing service holds no business records and cannot operate the business.

## 2. Signed licence

A licence file signed with Ed25519. The private key stays with the vendor server or offline signer; the app holds public keys selected by `key_id` so keys can be rotated.

| Claim | Meaning |
|---|---|
| `licence_id`, `business_id`, `key_id` | Identity |
| `installation_id`, `installation_key` | Binds to an activated hub |
| `modules`, `limits` | Branches, hubs, terminals, users as approved |
| `issued_at`, `not_before`, `expires_at` | Validity |
| `refresh_by`, `grace_days` | Offline policy; values are OPEN |

## 3. Activation and offline verification

```mermaid
sequenceDiagram
  participant V as Vendor admin
  participant L as Licensing service
  participant H as Hub
  V->>L: Manually issue licence and activation code
  H->>L: Activate with code and installation public key
  L->>L: Check status and limits, record activation
  L-->>H: Signed licence
  H->>H: Verify signature and binding, store
  Note over H: Later starts verify offline
  H->>L: Refresh when online
  L-->>H: Renewed, suspended or revoked, signed
```

Additional branch hubs activate online under the same business licence. Terminals are counted and admitted by their hub within the signed limit and do not contact the vendor. Limits across several offline hubs are checked at next contact, not before.

The hub records the latest time it has seen. A clock set earlier than that is flagged and does not extend validity.

## 4. Policy decisions

All rows are **OPEN — OWNER DECISION REQUIRED**. No interval is assumed.

| Topic | Options | Recommendation |
|---|---|---|
| Term | Perpetual with update period; time-limited | Owner's commercial choice |
| Renewal | Manual, new signed file; offline file import | Allow import of a signed file for poor connectivity |
| `refresh_by` | Short (faster revocation) or long (safer in outages) | Long enough to cover realistic outages |
| Grace | Fixed days with visible countdown | Start warnings well before expiry |
| After grace | (a) read, export, backup only; (b) also allow finishing open shifts and collecting debts; (c) keep selling with warnings | (b) |
| Revocation | Effective at next contact or at `refresh_by` | State the delay plainly |
| Device transfer | Vendor deactivates old and issues new; emergency offline file | Vendor-assisted, with a stated response time |
| Limits and modules | Branch, device, user counts | Owner decides (D-18) |

## 5. Guarantees in every state

| State | Post new business | Read, report, export, backup, restore |
|---|---|---|
| Valid | Yes | Yes |
| Refresh overdue or in grace | Yes, with warning | Yes |
| Expired after grace, suspended, revoked | Per approved policy; never interrupts an open draft or shift without notice | Yes |
| Licence file missing or corrupt | Per approved policy; offer re-activation or import | Yes |

No licence state deletes data, encrypts it away from the owner, or removes export (AC-63, AC-68). Sync upload of already recorded work continues so that nothing is stranded.

## 6. Limits of protection

Offline verification can be bypassed by someone who modifies the program. The design favours honest customers' continuity over strong anti-copying. A public source repository makes modification easier; repository visibility is an owner decision.
