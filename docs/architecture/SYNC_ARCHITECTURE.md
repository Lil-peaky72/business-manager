# Business Manager — Synchronization Architecture

**Status:** Proposed for owner review.

## 1. Four situations, kept distinct

| Situation | Coordination | Consistency |
|---|---|---|
| 1. Single offline PC | Local transactions only | Strong |
| 2. Several PCs on a LAN | Terminals send commands to one hub | Strong within the location; this is not replication |
| 3. Branches working independently | Each hub writes only its own stock and cash | Each branch strong; others' data may be stale |
| 4. Central sync | Hubs exchange events through the server | Eventual, with explicit exceptions |

If terminals cannot reach the hub they do not post. There is no hidden second database.

## 2. Local commit

One database transaction writes: documents and lines, movements, allocations, cash entries, `stock_balance`, audit row, `command_receipt` and `outbox` event. All or nothing. The network is never inside it.

```mermaid
sequenceDiagram
  participant T as Terminal
  participant H as Hub
  participant S as Server
  T->>H: PostSale(command_id)
  H->>H: authorize, check stock
  H->>H: one transaction: sale, movements, payment, audit, outbox
  H-->>T: saved locally, document number
  Note over T,H: A retry with the same command_id returns the same result
  H->>S: batch of signed events
  S->>S: verify, deduplicate, persist, apply
  S-->>H: per-event acknowledgement after commit
  H->>H: mark synced
```

## 3. Identity

| Identifier | Purpose |
|---|---|
| `command_id` | Stops a double click or lost LAN reply posting twice |
| `event_id` (UUIDv7) | Permanent identity of a committed fact |
| `(stream_id, epoch, seq)` | Order within one hub; gapless |
| `payload_hash`, device signature | Detects alteration; proves origin |

An event envelope also carries business, branch, user, device, type, schema version, `occurred_at` and causal references such as `sale_id`.

Command and event identifiers do not catch a person entering the same payment twice. The hub warns on repeated payment or supplier references.

## 4. Outbox, inbox, retries

- Outbox states: pending, sending, synced, failed, quarantined. Nothing is deleted on failure.
- Retry with exponential backoff and jitter, capped; also on reconnect and on request. The same event is sent unchanged.
- A crash during sending returns the item to pending.
- The server inbox is keyed by `event_id`. Same ID and same hash: acknowledge again. Same ID, different hash: quarantine and alert.

## 5. Ordering

- Applied in `seq` order per stream. A gap makes later events wait; the server asks for the missing number.
- Across streams only causal references matter. A transfer receipt waits for its dispatch.
- Device clocks never decide order or winners.

## 6. Server acknowledgement rules

| Result | Meaning | Hub action |
|---|---|---|
| `accepted` | Durably stored and applied | Mark synced |
| `accepted_with_exception` | Stored; a business rule needs review | Mark synced, show conflict |
| `duplicate` | Already stored, identical | Mark synced |
| `waiting` | Missing predecessor | Keep, send predecessor |
| `quarantined` | Bad signature, tenant, schema or hash; stored aside | Keep, show failure |
| No reply or error | Unknown | Retry |

Acknowledge only after the database commit. A valid event describing something that physically happened is never rejected for breaking a business rule.

## 7. Pull

The server keeps a change feed per business. Its position is allocated from a per-business counter locked in the same transaction, so a hub's cursor cannot skip a late commit. The hub applies each page and saves the cursor in one local transaction. Pulls are filtered by the device's branch scope.

## 8. Conflicts

| Case | Prevention | If it still happens |
|---|---|---|
| Stock oversold | One writing hub per location | Exception; owner adjusts, backorders or reverses |
| Payments exceed an invoice across branches | Collect at the owning branch while offline (OPEN) | Excess becomes visible unallocated credit |
| Same line returned twice | Returns at the owning branch (OPEN) | Exception; second refund flagged for recovery |
| Credit limit exceeded across branches | Not preventable offline | Flag to owner |
| Transfer mismatch | Separate dispatch and receipt | Discrepancy stays in transit until resolved |
| Master data edited twice | Version check; server is the authority for shared master data | Second edit held for a person to choose |
| User disabled while a hub was offline | Permission expiry | Events accepted and flagged |
| Revoked device uploads | Revocation list | Quarantine for owner review; never discard |

No posted sale, payment, movement or journal is ever resolved by last-write-wins. Resolution is a new event; originals remain.

```mermaid
stateDiagram-v2
  [*] --> Pending
  Pending --> Sending
  Sending --> Synced: accepted or duplicate
  Sending --> Pending: no reply
  Sending --> Waiting: predecessor missing
  Waiting --> Pending
  Sending --> Quarantined: invalid
  Sending --> Conflict: accepted with exception
  Conflict --> Synced: resolution event
```

The user sees: offline, pending, syncing, synced, failed, conflict (AC-61).

## 9. Recovery

| Failure | Behaviour |
|---|---|
| Connection drops mid-batch | Per-event acknowledgement; resend the rest |
| Server commits but reply is lost | Resend is a duplicate |
| Power cut during posting | Transaction fully present or absent; terminal retries its `command_id` |
| Hub restored from backup | New `epoch`; new number prefix; pull the server's copy of its own events after the backup point before posting stock, where online |
| Hub restored while offline | Warn that newer work may exist on the server or be lost; require owner confirmation and a stock count |
| Replacement hub | Register new device, revoke old, restore, pull |

A restored hub never reuses an epoch and number combination. The new prefix prevents repeated document numbers without contacting the server.

## 10. Multi-branch

Branch hubs share catalogue, prices, suppliers and customer identity; they keep their own stock, cash and documents. Who may edit shared master data while offline is **OPEN**; interim: the owner or delegate at one designated location. A consolidated view shows each branch's last sync time so stale totals are not read as current.

## 11. Tests required before a sync release

Interrupted upload at each step; repeated and reordered delivery; same ID with altered payload; two branches paying one invoice; restore then upload; month-long offline backlog; clock moved backwards; cursor under concurrent server commits; terminal retry after hub restart. Property tests assert that balances equal the sum of the ledger after any delivery order.
