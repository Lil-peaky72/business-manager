// A real service on a fresh PostgreSQL database, and a computer that talks to it.
// BM_TEST_DATABASE_URL must point to a server where databases may be created.
import { generateKeyPairSync, randomBytes, sign as signWith, type KeyObject } from "node:crypto";
import { readFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import pg from "pg";
import { isSignedBy, keyId, replyText, requestText, ServerKey, sha256Hex } from "../src/crypto.ts";
import type { Exception, Verdict, WireEvent } from "../src/events.ts";
import { createService } from "../src/http.ts";

export type Json = Record<string, unknown>;
export const id = (): string => randomBytes(16).toString("hex");

export interface World { url: string; key: Pick<ServerKey, "publicKey">; admin: pg.Client; app: pg.Pool; logs: string[]; close: () => Promise<void> }

export async function world(budget?: number): Promise<World> {
  const base = process.env["BM_TEST_DATABASE_URL"];
  if (!base) throw new Error("BM_TEST_DATABASE_URL is not set");
  const running = process.env["BM_TEST_SERVICE_URL"];
  if (running) return outside(running, base);
  const [name, password] = [`bm_test_${randomBytes(4).toString("hex")}`, randomBytes(8).toString("hex")];
  const root = new pg.Client({ connectionString: base });
  await root.connect();
  await root.query("SELECT pg_advisory_lock(1)");
  if (!(await root.query("SELECT 1 FROM pg_roles WHERE rolname='bm_app'")).rowCount) await root.query("CREATE ROLE bm_app NOLOGIN NOBYPASSRLS");
  await root.query("SELECT pg_advisory_unlock(1)");
  await root.query(`CREATE ROLE ${name}_owner LOGIN PASSWORD '${password}'`);
  await root.query(`CREATE ROLE ${name}_app LOGIN PASSWORD '${password}' IN ROLE bm_app`);
  await root.query(`CREATE DATABASE ${name} OWNER ${name}_owner`);
  const link = (user: string): string => { const url = new URL(base); url.username = user; url.password = password; url.pathname = `/${name}`; return url.toString(); };
  const admin = new pg.Client({ connectionString: link(`${name}_owner`), options: "-c search_path=bm_center" });
  await admin.connect();
  await admin.query(readFileSync(new URL("../schema/001_init.sql", import.meta.url), "utf8"));
  const app = new pg.Pool({ connectionString: link(`${name}_app`), options: "-c search_path=bm_center" });
  const key = new ServerKey(randomBytes(32));
  const logs: string[] = [];
  const server = createService(app, key, (line) => logs.push(line), budget);
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return {
    url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, key, admin, app, logs,
    close: async () => {
      await new Promise((done) => { server.close(done); server.closeAllConnections(); });
      await app.end(); await admin.end();
      await root.query(`DROP DATABASE ${name} WITH (FORCE)`); await root.query(`DROP ROLE ${name}_owner`); await root.query(`DROP ROLE ${name}_app`);
      await root.end();
    },
  };
}

/** A service that runs already, such as the function on Supabase. */
async function outside(url: string, database: string): Promise<World> {
  const admin = new pg.Client({ connectionString: database, options: "-c search_path=bm_center" });
  await admin.connect();
  const app = new pg.Pool({ connectionString: database });
  app.on("connect", (client) => { void client.query("SET ROLE bm_app; SET search_path = bm_center"); });
  const { publicKey } = await (await fetch(`${url}/v1/key`)).json() as { publicKey: string };
  return { url, key: { publicKey: Buffer.from(publicKey, "hex") }, admin, app, logs: [], close: async () => { await app.end(); await admin.end(); } };
}

export async function issue(w: World, kind: "enrol" | "replace", businessId?: string, deviceId?: string): Promise<string> {
  const secret = id();
  await w.admin.query("INSERT INTO enrolment_code(code_hash,kind,business_id,device_id,expires_at) VALUES ($1,$2,$3,$4,now()+interval '1 day')", [sha256Hex(secret), kind, businessId ?? null, deviceId ?? null]);
  return secret;
}

export class Computer {
  readonly w: World; readonly key: KeyObject; readonly publicKey: string;
  businessId: string; deviceId: string; branchId: string; owner: string; prefix = "MAIN"; epoch = 1; seq = 0;
  constructor(w: World, from?: { businessId: string; owner: string; branchId: string; deviceId: string; prefix: string }) {
    this.w = w;
    const pair = generateKeyPairSync("ed25519");
    this.key = pair.privateKey;
    this.publicKey = pair.publicKey.export({ format: "der", type: "spki" }).subarray(12).toString("hex");
    this.businessId = from?.businessId ?? id(); this.owner = from?.owner ?? id(); this.branchId = from?.branchId ?? id(); this.deviceId = from?.deviceId ?? id(); this.prefix = from?.prefix ?? "MAIN";
  }
  sign(text: string): string { return signWith(null, Buffer.from(text), this.key).toString("hex"); }
  async call(method: string, path: string, body?: unknown, change: { time?: number; nonce?: string; device?: string; signed?: string } = {}): Promise<{ status: number; body: any }> {
    const sent = body === undefined ? Buffer.alloc(0) : Buffer.from(JSON.stringify(body));
    const time = String(change.time ?? Math.floor(Date.now() / 1000)); const nonce = change.nonce ?? id();
    const response = await fetch(this.w.url + path, { method, ...(body === undefined ? {} : { body: sent }), headers: { "x-bm-device": change.device ?? this.deviceId, "x-bm-time": time, "x-bm-nonce": nonce, "x-bm-signature": change.signed ?? this.sign(requestText(method, path, time, nonce, sent)) } });
    const received = Buffer.from(await response.arrayBuffer());
    if (!isSignedBy(this.w.key.publicKey, replyText(nonce, response.status, received), response.headers.get("x-bm-signature") ?? "")) throw new Error("the answer was not signed");
    return { status: response.status, body: JSON.parse(received.toString()) };
  }
  async enrol(): Promise<this> {
    const code = await issue(this.w, "enrol");
    const { status, body } = await this.call("POST", "/v1/enrol", { code, businessId: this.businessId, businessName: "Test Traders", deviceId: this.deviceId, branchId: this.branchId, numberPrefix: this.prefix, epoch: 1, publicKey: this.publicKey });
    if (status !== 200) throw new Error(JSON.stringify(body));
    await this.accepted([this.event("baseline", [this.row("business", { id: this.businessId, owner_user_id: this.owner, name: "Test Traders" }), this.row("branch", { id: this.branchId, code: this.prefix, name: "Main" })])]);
    return this;
  }
  row(t: string, r: Json): { t: string; r: Json } { return { t, r: t === "business" ? r : { business_id: this.businessId, ...r } }; }
  /** The next event in this computer's stream, signed. */
  event(type: string, rows: { t: string; r: Json }[], extra: Json = {}, change: Partial<WireEvent> = {}): WireEvent {
    const payload = JSON.stringify({ rows, actor: this.owner, ...extra });
    const event: WireEvent = { eventId: id(), streamId: this.deviceId, epoch: this.epoch, seq: change.seq ?? ++this.seq, type, schemaVersion: 1, occurredAt: "2026-12-29T08:00:00.000Z", payload, payloadHash: sha256Hex(payload), signature: "", ...change };
    return this.resign(event);
  }
  resign(event: WireEvent): WireEvent {
    return { ...event, signature: this.sign(["BM-EVENT-1", this.businessId, event.streamId, event.epoch, event.seq, event.eventId, event.type, event.schemaVersion, event.occurredAt, event.payloadHash].join("\n")) };
  }
  async send(events: unknown[]): Promise<Verdict[]> { const { status, body } = await this.call("POST", "/v1/events", { events }); if (status !== 200) throw new Error(JSON.stringify(body)); return body.results as Verdict[]; }
  async accepted(events: unknown[]): Promise<void> { for (const v of await this.send(events)) if (v.result !== "accepted") throw new Error(JSON.stringify(v)); }
  async exceptions(events: unknown[]): Promise<Exception[]> { return (await this.send(events)).flatMap((v) => v.exceptions ?? []); }
  async feed(after = 0): Promise<{ events: any[]; position: number; more: boolean }> { return (await this.call("GET", `/v1/feed?after=${after}&limit=200`)).body; }
  /** Invites and joins a computer for a second branch. */
  async second(): Promise<Computer> {
    const [code, branchId, deviceId] = [id(), id(), id()];
    await this.accepted([
      this.event("branch.created", [this.row("branch", { id: branchId, code: "TWO", name: "Second" })]),
      this.event("device.invited", [], { command: { codeHash: sha256Hex(code), deviceId, branchId, numberPrefix: "TWO", expiresAt: new Date(Date.now() + 3600_000).toISOString() } }),
    ]);
    const other = new Computer(this.w, { businessId: this.businessId, owner: this.owner, branchId, deviceId, prefix: "TWO" });
    const { status, body } = await other.call("POST", "/v1/join", { code, publicKey: other.publicKey });
    if (status !== 200) throw new Error(JSON.stringify(body));
    return other;
  }
}
export { keyId };
