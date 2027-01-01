# Business Manager central service

Receives signed events from the computers of a business and shares the records that every branch needs. It is optional: without it, each computer works alone.

**The customer owns and runs it** (D-29). The developer of Business Manager has no access to it.

Contract: [`docs/architecture/SYNC_CONTRACT.md`](../docs/architecture/SYNC_CONTRACT.md). The developer deploys it nowhere. It runs in either of two ways.

## On Supabase

For a customer without a server. The app shows these steps, with the texts ready to copy, under **Business Settings, Computers, I have none yet**:

1. Make an account and an empty project at supabase.com. The account belongs to the customer, because it holds their records.
2. **SQL Editor:** paste [`supabase/1-database.sql`](supabase/1-database.sql) and press **Run**.
3. **Edge Functions, Deploy a new function, Via Editor:** paste [`supabase/2-function.ts`](supabase/2-function.ts), name it `bm`, and deploy.
4. On the page of that function, under **Details** or **Settings**, switch off **Verify JWT with legacy secret**. Look again after every change of the function, because Supabase may switch it on. The service checks every request itself, by the signature of the computer.
5. Open the address of the function once, which makes the service's key. Then run `select bm_center.setup_code();` in the SQL Editor. The code connects one business, once, within a day.

In the SQL Editor, `select * from bm_center.computers;` lists the computers, and `select bm_center.replacement_code('ARUSHA');` lets a restored computer take its place back. Check who is asking first.

Everything is in the schema `bm_center`, which Supabase does not offer through its own data API. The key of the service is in the table `service_key`: whoever can read it can pretend to be the service.

Supabase pauses a free project that nobody used for a week, and keeps no backups of it. The computers keep their own records and backups, and send what waits when the project is opened again. The limits and prices are Supabase's, and can change.

Both files are made from the source by `npm run supabase`. Never edit them.

### Updating it

Version 0.5.0 of the app needs version 0.5.0 of both files. Do this before the computers get the new version: the new service understands the old app, but the old service sets aside what it does not know, such as a notice.

1. **SQL Editor:** paste [`schema/002_people.sql`](schema/002_people.sql) and press **Run**. The records stay. `1-database.sql` is only for an empty project.
2. **Edge Functions, `bm`, Code:** replace everything with the new [`supabase/2-function.ts`](supabase/2-function.ts), and deploy.
3. Check that **Verify JWT with legacy secret** is still off.

On your own server: stop the service, replace its files, run `schema/002_people.sql` with the owner role, and start it again.

## On your own server

Needs Node 22.18 or newer and PostgreSQL 16. The only dependency at run time is `pg`.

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

`BM_TEST_DATABASE_URL=postgres://… npm test` creates and removes its own databases. With `BM_TEST_SERVICE_URL` too, the same tests run against a service that is already running; `scripts/local-supabase.sh` starts one in Docker.

## Before real use

Hosting, database backups and point-in-time recovery, monitoring, log retention, rate limits at the proxy, and who in the business may administer a database that holds customers' records.
