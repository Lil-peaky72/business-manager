// The HTTP surface. Every request is signed by a computer; every answer by the service.
import { createServer, type IncomingMessage, type Server } from "node:http";
import type { Pool, PoolClient } from "pg";
import { isSignedBy, replyText, requestText, sha256Hex, type ServerKey } from "./crypto.ts";
import { acceptEvents, readFeed, readOwn, type Device } from "./events.ts";

const MAX_BODY = 8 * 1024 * 1024;
const MAX_EVENTS = 100;
const CLOCK_SECONDS = 300;
type Json = Record<string, unknown>;

/** An answer that is not a success. `code` is stable; `message` is for people. */
class Refusal extends Error {
  readonly status: number; readonly code: string; readonly extra: Json;
  constructor(status: number, code: string, message: string, extra: Json = {}) { super(message); this.status = status; this.code = code; this.extra = extra; }
}
const refuse = (status: number, code: string, message: string, extra?: Json): never => { throw new Refusal(status, code, message, extra); };

async function readBody(request: IncomingMessage): Promise<Buffer> {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of request as AsyncIterable<Buffer>) {
    size += chunk.length;
    if (size > MAX_BODY) refuse(413, "too_large", "The request is too large.");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/** Runs work as one business. Row-level security sees nothing else. */
async function asBusiness<T>(pool: Pool, businessId: string, work: (client: PoolClient) => Promise<T>): Promise<T> {
  const client = await pool.connect();
  let broken: Error | undefined;
  try {
    await client.query("BEGIN");
    await client.query("SELECT set_config('app.business_id',$1,true)", [businessId]);
    const result = await work(client);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK").catch((failure: Error) => { broken = failure; });
    throw error;
  } finally { client.release(broken); }
}

const header = (request: IncomingMessage, name: string): string => { const value = request.headers[name]; return typeof value === "string" ? value : ""; };
const parse = (body: Buffer): Json => { try { const value: unknown = JSON.parse(body.toString("utf8")); if (value !== null && typeof value === "object") return value as Json; } catch { /* below */ } return refuse(400, "unreadable", "The request could not be read."); };
const field = (body: Json, name: string, pattern = /^.{1,200}$/): string => { const value = body[name]; return typeof value === "string" && pattern.test(value) ? value : refuse(400, "unreadable", `${name} is missing or not valid.`); };
const number = (value: string | null): number => { const n = Number(value); return Number.isSafeInteger(n) && n >= 0 ? n : refuse(400, "unreadable", "A number is not valid."); };
const HEX32 = /^[0-9a-f]{32}$/; const KEY = /^[0-9a-f]{64}$/;

function checkSignature(request: IncomingMessage, publicKey: Buffer, body: Buffer): void {
  const [time, nonce] = [header(request, "x-bm-time"), header(request, "x-bm-nonce")];
  if (!/^[0-9a-f]{32}$/.test(nonce) || !isSignedBy(publicKey, requestText(request.method!, request.url!, time, nonce, body), header(request, "x-bm-signature"))) refuse(401, "not_authenticated", "This computer could not be recognised.");
  const now = Math.floor(Date.now() / 1000);
  if (!(Math.abs(Number(time) - now) <= CLOCK_SECONDS)) refuse(401, "clock", "This computer's clock is wrong.", { serverTime: now });
}
async function useNonce(pool: Pool, deviceId: string, nonce: string): Promise<void> {
  await pool.query("DELETE FROM request_nonce WHERE seen_at < now() - interval '20 minutes'");
  const fresh = await pool.query("INSERT INTO request_nonce(device_id,nonce) VALUES ($1,$2) ON CONFLICT DO NOTHING", [deviceId, nonce]);
  if (!fresh.rowCount) refuse(401, "repeated", "This request was already used.");
}
async function authenticate(pool: Pool, request: IncomingMessage, body: Buffer): Promise<Device> {
  const deviceId = header(request, "x-bm-device");
  const { rows } = await pool.query<{ business_id: string; branch_id: string; public_key: Buffer; number_prefix: string; epoch: string; status: Device["status"] }>("SELECT * FROM find_device($1)", [deviceId]);
  const row = rows[0] ?? refuse(401, "not_authenticated", "This computer could not be recognised.");
  checkSignature(request, row.public_key, body);
  await useNonce(pool, deviceId, header(request, "x-bm-nonce"));
  return { businessId: row.business_id, deviceId, branchId: row.branch_id, publicKey: row.public_key, numberPrefix: row.number_prefix, epoch: Number(row.epoch), status: row.status };
}

const enrolled = (d: { businessId: string; deviceId: string; branchId: string; numberPrefix: string; epoch: number }): Json => ({ businessId: d.businessId, deviceId: d.deviceId, branchId: d.branchId, numberPrefix: d.numberPrefix, epoch: d.epoch });
const badCode = (): never => refuse(403, "invalid_code", "That code is wrong, was already used or has expired.");
interface Redeemed { business_id: string | null; device_id: string | null; branch_id: string | null; number_prefix: string | null }
const redeem = async (c: PoolClient, code: string, kind: string): Promise<Redeemed | undefined> => (await c.query<Redeemed>("SELECT * FROM redeem_code($1,$2)", [sha256Hex(code), kind])).rows[0];

async function enrol(pool: Pool, body: Json): Promise<Json> {
  const businessId = field(body, "businessId", HEX32);
  const device = { businessId, deviceId: field(body, "deviceId", HEX32), branchId: field(body, "branchId", HEX32), numberPrefix: field(body, "numberPrefix", /^[A-Z0-9]{1,24}$/), epoch: number(String(body["epoch"])) };
  return asBusiness(pool, businessId, async (c) => {
    if (!(await redeem(c, field(body, "code", HEX32), "enrol"))) badCode();
    // Someone else's business id shows up as a clash, never as data.
    const made = await c.query("INSERT INTO tenant(business_id,name) VALUES ($1,$2) ON CONFLICT DO NOTHING", [businessId, field(body, "businessName", /^.{1,160}$/)]);
    if (!made.rowCount) refuse(409, "already_connected", "This business is already connected. Ask for a replacement code instead.");
    await c.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,$6,'active')",
      [device.deviceId, businessId, device.branchId, Buffer.from(field(body, "publicKey", KEY), "hex"), device.numberPrefix, device.epoch]);
    return enrolled(device);
  });
}
async function join(pool: Pool, body: Json): Promise<Json> {
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const code = (await redeem(client, field(body, "code", HEX32), "join")) ?? badCode();
    await client.query("SELECT set_config('app.business_id',$1,true)", [code.business_id]);
    await client.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,1,'active')",
      [code.device_id, code.business_id, code.branch_id, Buffer.from(field(body, "publicKey", KEY), "hex"), code.number_prefix]);
    await client.query("COMMIT");
    return enrolled({ businessId: code.business_id!, deviceId: code.device_id!, branchId: code.branch_id!, numberPrefix: code.number_prefix!, epoch: 1 });
  } catch (error) { await client.query("ROLLBACK").catch(() => undefined); throw error; } finally { client.release(); }
}
/** A restored computer takes over its own place with a new key, epoch and prefix. */
async function replace(pool: Pool, body: Json): Promise<Json> {
  const [businessId, deviceId] = [field(body, "businessId", HEX32), field(body, "deviceId", HEX32)];
  const publicKey = Buffer.from(field(body, "publicKey", KEY), "hex");
  return asBusiness(pool, businessId, async (c) => {
    const current = (await c.query<{ branch_id: string; public_key: Buffer; number_prefix: string; epoch: string; status: string }>("SELECT branch_id,public_key,number_prefix,epoch,status FROM device WHERE device_id=$1 FOR UPDATE", [deviceId])).rows[0] ?? badCode();
    // The same computer asking again after an interruption.
    if (current.status === "recovering" && current.public_key.equals(publicKey)) return enrolled({ businessId, deviceId, branchId: current.branch_id, numberPrefix: current.number_prefix, epoch: Number(current.epoch) });
    const code = await redeem(c, field(body, "code", HEX32), "replace");
    if (!code || code.business_id !== businessId || code.device_id !== deviceId) badCode();
    if (current.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
    const epoch = Number(current.epoch) + 1;
    const numberPrefix = `${current.number_prefix.replace(/R\d+$/, "")}R${epoch}`;
    await c.query("UPDATE device SET public_key=$2,epoch=$3,number_prefix=$4,status='recovering' WHERE device_id=$1", [deviceId, publicKey, epoch, numberPrefix]);
    return enrolled({ businessId, deviceId, branchId: current.branch_id, numberPrefix, epoch });
  });
}

async function route(pool: Pool, key: ServerKey, request: IncomingMessage, body: Buffer): Promise<unknown> {
  const url = new URL(request.url!, "http://service");
  const path = `${request.method} ${url.pathname}`;
  if (path === "GET /health") { await pool.query("SELECT 1"); return { ok: true }; }
  if (path === "GET /v1/key") return { publicKey: key.publicKey.toString("hex") };
  if (path === "POST /v1/enrol" || path === "POST /v1/join" || path === "POST /v1/replace") {
    const json = parse(body);
    // Proves that whoever holds the code also holds the key being registered.
    checkSignature(request, Buffer.from(field(json, "publicKey", KEY), "hex"), body);
    return path.endsWith("enrol") ? enrol(pool, json) : path.endsWith("join") ? join(pool, json) : replace(pool, json);
  }
  const device = await authenticate(pool, request, body);
  if (path === "POST /v1/events") {
    const events = parse(body)["events"];
    if (!Array.isArray(events) || events.length > MAX_EVENTS) return refuse(400, "unreadable", "Send up to 100 events at a time.");
    // A computer that was cut off is still heard: what it sends is set aside for the owner.
    const results = await asBusiness(pool, device.businessId, async (c) => {
      const verdicts = await acceptEvents(c, device, events);
      await c.query("UPDATE device SET last_seen_at=now() WHERE device_id=$1", [device.deviceId]);
      return verdicts;
    });
    if (device.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
    return { results };
  }
  if (device.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
  return asBusiness(pool, device.businessId, async (c) => {
    switch (path) {
      case "GET /v1/feed": return readFeed(c, device, number(url.searchParams.get("after")), Math.min(Math.max(number(url.searchParams.get("limit") ?? "200"), 1), 500));
      case "GET /v1/recovery":
        if (device.status !== "recovering") refuse(409, "not_recovering", "This computer is not being restored.");
        return readOwn(c, device, number(url.searchParams.get("epoch")), number(url.searchParams.get("after")));
      case "POST /v1/recovered":
        if (parse(body)["epoch"] !== device.epoch) refuse(409, "wrong_epoch", "Start the recovery again.");
        await c.query("UPDATE device SET status='active' WHERE device_id=$1 AND status='recovering'", [device.deviceId]);
        return { ok: true };
      case "GET /v1/devices":
        return (await c.query<Record<string, unknown>>("SELECT device_id,branch_id,number_prefix,status,enrolled_at,last_seen_at FROM device ORDER BY enrolled_at")).rows
          .map((d) => ({ deviceId: d["device_id"], branchId: d["branch_id"], numberPrefix: d["number_prefix"], status: d["status"], enrolledAt: d["enrolled_at"], lastSeenAt: d["last_seen_at"] }));
      default: return refuse(404, "not_found", "There is nothing at this address.");
    }
  });
}

export function createService(pool: Pool, key: ServerKey, log: (line: string) => void = console.error): Server {
  const server = createServer((request, response) => {
    void (async () => {
      let [status, answer]: [number, unknown] = [200, undefined];
      try { answer = await route(pool, key, request, await readBody(request)); } catch (error) {
        if (error instanceof Refusal) [status, answer] = [error.status, { code: error.code, message: error.message, ...error.extra }];
        else {
          // Never the records themselves, only what kind of failure it was.
          log(`${request.method} ${request.url?.split("?")[0]}: ${error instanceof Error ? `${error.name} ${(error as { code?: string }).code ?? ""}` : "failure"}`);
          [status, answer] = [503, { code: "unavailable", message: "The service had a problem. Nothing was lost; try again." }];
        }
      }
      const body = Buffer.from(JSON.stringify(answer));
      response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store", "x-bm-signature": key.sign(replyText(header(request, "x-bm-nonce"), status, body)) });
      response.end(body);
    })();
  });
  server.requestTimeout = 60_000;
  server.headersTimeout = 10_000;
  return server;
}
