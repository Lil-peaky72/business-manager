# Synchronization Contract (Milestone 10)

**Status:** Implemented and tested between real encrypted databases and a real service, on PostgreSQL 16 and on a local Supabase. Nothing is deployed. Each customer makes their own service ([how](../../server/README.md#on-supabase)).

Design: [Synchronization architecture](SYNC_ARCHITECTURE.md). App side: `crates/business-manager-sync`. Service: [`server/`](../../server/README.md).

## 1. Parts

| Part | Role |
|---|---|
| `outbox.rs` in the database crate | Turns every committed change into one event in the same transaction, whichever service made it |
| `business-manager-sync` | Signs and sends events, receives shared records, holds conflicts, recovers a restored computer |
| `server/` | Accepts events exactly once and in order, keeps the shared feed, finds conflicts |
| `worker.rs` in the desktop app | Looks every 15 seconds: sends what waits, and asks for changes at least once a minute |

A computer that is not connected queues nothing and never uses the network.

## 2. Who owns which record

| Group | Tables | Rule |
|---|---|---|
| Shared (17) | Business, branches, users, roles, employees, products, units, prices, locations, customers, suppliers, expense categories | Every branch sees them. The second of two clashing edits waits for a person |
| Branch facts (35) | Stock, sales, payments, purchasing, money, audit | Written only by the one computer of that branch. Never merged or overwritten |
| Local (18) | Settings, keys, queues, licences, backups, sign-in state, derived balances | Never leave the computer. Password hashes are removed from user records before sending |

A test fails if a new table is not placed in one of these groups.

## 3. Endpoints

All bodies are JSON. All except `/health` and `/v1/key` are signed.

| Method and path | Purpose |
|---|---|
| `GET /health` | Database reachable |
| `GET /v1/key` | The service's public key. The app accepts it only if it matches the code the owner typed |
| `POST /v1/enrol` | First computer of a business, with a code from the operator |
| `POST /v1/join` | Another branch's computer, with a code from the owner (`BM1-…`). Answers who was invited |
| `POST /v1/person` | One more person on a branch's computer, with a code from the owner (`BM2-…`). Answers who was invited |
| `POST /v1/replace` | A restored computer takes its place back, with a code from the operator |
| `POST /v1/events` | Up to 100 events; one verdict each |
| `GET /v1/feed?after=` | Shared records changed since a position |
| `GET /v1/recovery?epoch=&after=` | A recovering computer's own earlier events |
| `POST /v1/recovered` | Recovery finished |
| `GET /v1/devices` | Computers of this business |
| `GET /v1/branches?from=&to=` | For each branch: sales, returns, money now, last sale, last heard from. First computer only |
| `GET /v1/stock?products=` | Up to 50 products: the quantity in each branch. First computer only |

**Request signature** (Ed25519, header `x-bm-signature`), over:

```text
BM-REQUEST-1 \n method \n path \n time \n nonce \n sha256(body)
```

with `x-bm-device`, `x-bm-time` and `x-bm-nonce`. A used nonce or an old time is refused; a wrong clock is corrected from the service's time. Every answer is signed by the service over the same nonce, so a proxy cannot invent an acknowledgement.

**Event:** `eventId`, `streamId` (the computer), `epoch`, `seq` (no gaps), `type`, `schemaVersion`, `occurredAt`, `payload`, `payloadHash`, `signature`.

**Verdicts:** `accepted`, `accepted_with_exception`, `duplicate`, `waiting` (an earlier number is missing), `quarantined`. An answer is given only after the service has committed. A service that has little time for each request, as on Supabase, may answer only the first part of a batch; the app sends the rest again.

**All branches:** the service adds these figures up from the events it holds. It answers only the first computer of the business, and the app asks only for the owner. Nothing is stored on that computer, and no branch receives the figures of another.

## 4. Tenant isolation

- The business comes from the computer's registered key, never from the request.
- PostgreSQL row-level security is forced on every business table, and the service's own role cannot bypass it.
- An event that names another business, another branch's facts or a password hash is set aside.

## 5. Offline and online

| Always works offline | Needs the service |
|---|---|
| Selling, payments, returns, stock, purchasing, expenses, counts, reports, backup, export | Seeing other branches' changes |
| Changing shared records (may become a conflict) | Connecting, adding branches, inviting people and cutting off computers |
| | Finishing the recovery of a connected computer |
| **Not available once connected:** transfers of stock between branches, because each branch has its own ledger owner | |

## 6. Conflicts

| Kind | Meaning | Decision |
|---|---|---|
| `edited_elsewhere` | Two people changed the same shared record | Keep mine or keep the other |
| `name_taken` | Two records claim the same code or name | Rename, then keep mine |
| `stock_negative` | More left a location than was there | Count the stock |
| `over_credit_limit` | Branches together passed a customer's limit | Note it |
| `cannot_apply` | A shared record clashes with one on this computer | Fix the local record |

Records that depend on a held record wait with it and are applied by themselves afterwards.

## 7. Restoring a connected computer

1. Restoring a backup sets the computer to *recovering*: it can be read, exported and backed up, but not written.
2. The operator issues a replacement code. The service gives the computer a new epoch and a new number prefix.
3. The app sends what the backup still held, fetches what it had sent after the backup, and rebuilds the balances.
4. The owner confirms that stock and cash were counted. All record checks must pass. Then work continues.

Work that was never sent and is newer than the backup is lost. The report says until when the records are complete.

## 8. Known limits

- One computer per branch. Several terminals on one local network (D-25) are not built.
- A second branch that already has records on the first computer cannot yet be moved to its own computer. Connecting is refused with an explanation instead of splitting its ledger.
- The service checks which **computer** sent something, not whether the **person** had the permission. The app checks permissions before recording.
- Business records are stored readable in the service's database. Row-level security separates businesses, but whoever administers that database could read them. Who hosts it must be decided with this in mind.
