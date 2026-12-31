// For whoever runs the service. It creates keys, the schema and one-time codes.
// It never reads or prints business records.
import { randomBytes } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import pg from "pg";
import { adminDatabaseUrl, serverKey } from "./config.ts";
import { keyId, sha256Hex } from "./crypto.ts";

const [command, ...args] = process.argv.slice(2);

async function withDatabase<T>(work: (client: pg.Client) => Promise<T>): Promise<T> {
  const client = new pg.Client({ connectionString: adminDatabaseUrl() });
  await client.connect();
  try { return await work(client); } finally { await client.end(); }
}
async function code(kind: "enrol" | "replace", businessId?: string, deviceId?: string): Promise<void> {
  const secret = randomBytes(16).toString("hex");
  await withDatabase((c) => c.query("INSERT INTO bm_center.enrolment_code(code_hash,kind,business_id,device_id,expires_at) VALUES ($1,$2,$3,$4,now()+interval '1 day')", [sha256Hex(secret), kind, businessId ?? null, deviceId ?? null]));
  console.log(`BM1-${secret}-${keyId(serverKey().publicKey)}`);
}

switch (command) {
  case "keygen": {
    const file = args[0];
    if (!file) throw new Error("usage: keygen FILE");
    if (existsSync(file)) throw new Error("that file exists; a service key is never overwritten");
    writeFileSync(file, `${randomBytes(32).toString("hex")}\n`, { mode: 0o600, flag: "wx" });
    console.log("Key written. Keep a copy offline: without it every computer must be connected again.");
    break;
  }
  case "init-db":
    await withDatabase((c) => c.query(readFileSync(new URL("../schema/001_init.sql", import.meta.url), "utf8")));
    console.log("Schema created.");
    break;
  case "enrol-code": await code("enrol"); break;
  case "replace-code": {
    const [businessId, deviceId] = args;
    if (!businessId || !deviceId) throw new Error("usage: replace-code BUSINESS_ID DEVICE_ID");
    await code("replace", businessId, deviceId);
    break;
  }
  // To find the ids that replace-code needs. The prefix starts the document numbers of that computer.
  case "computers":
    for (const row of (await withDatabase((c) => c.query("SELECT business_id,device_id,number_prefix,status,to_char(last_seen_at,'YYYY-MM-DD') AS seen FROM bm_center.device ORDER BY business_id,number_prefix"))).rows)
      console.log(`${row.business_id}  ${row.device_id}  ${row.number_prefix}  ${row.status}  last seen ${row.seen ?? "never"}`);
    break;
  default: console.log("commands: keygen FILE | init-db | enrol-code | computers | replace-code BUSINESS_ID DEVICE_ID");
}
