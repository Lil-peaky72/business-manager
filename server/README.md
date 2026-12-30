# Business Manager central service

Receives signed events from the computers of a business and shares the records that every branch needs. It is optional: without it, each computer works alone.

**The customer owns and runs it** (D-29). The developer of Business Manager has no access to it.

Contract: [`docs/architecture/SYNC_CONTRACT.md`](../docs/architecture/SYNC_CONTRACT.md). It is **not deployed** and no hosting is approved.

Needs Node 22.18 or newer and PostgreSQL 16. The only dependency at run time is `pg`.

## Set up

1. Create a database, an owner role for it, and a role `bm_app` with `NOLOGIN NOBYPASSRLS`. Create a login role that is a member of `bm_app` for the service.
2. Set the variables below, then run:

```sh
npm ci --omit=dev
npm run admin -- keygen /secure/service.key
npm run admin -- init-db
npm run admin -- enrol-code      # give this code to the owner of one business
npm start
```

| Variable | Used by |
|---|---|
| `BM_DATABASE_URL` | Service, with the member of `bm_app` |
| `BM_ADMIN_DATABASE_URL` | Admin tool, with the owner role |
| `BM_SERVER_KEY_FILE` | Both |

Put a TLS proxy in front. The app refuses plain `http` except to its own computer.

Keep an offline copy of the service key. Without it, every computer must be connected again.

`npm run admin -- computers` lists the computers. `npm run admin -- replace-code BUSINESS_ID DEVICE_ID` lets a restored computer take its place back. Check who is asking first.

## Test

`BM_TEST_DATABASE_URL=postgres://… npm test` creates and removes its own databases.

## Before real use

Hosting, database backups and point-in-time recovery, monitoring, log retention, rate limits at the proxy, and who in the business may administer a database that holds customers' records.
