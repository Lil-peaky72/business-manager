// What the service answers. Every request is signed by a computer; every answer by the service.
import { Buffer } from "node:buffer";
import type { Pool, PoolClient } from "pg";
import { readBranches, readStock } from "./branches.ts";
import { isSignedBy, replyText, requestText, sha256Hex, type ServerKey } from "./crypto.ts";
import { enterBusiness, inTransaction } from "./database.ts";
import { acceptEvents, readFeed, readOwn, type Device } from "./events.ts";

export const MAX_BODY = 8 * 1024 * 1024;
const MAX_EVENTS = 100;
const CLOCK_SECONDS = 300;
type Json = Record<string, unknown>;

/** A request, whatever carried it here. `url` is the path and the query that were signed. */
export interface Incoming { method: string; url: string; header: (name: string) => string; body: Buffer }
export interface Answer { status: number; body: Buffer; signature: string }

/** An answer that is not a success. `code` is stable; `message` is for people. */
class Refusal extends Error {
  readonly status: number; readonly code: string; readonly extra: Json;
  constructor(status: number, code: string, message: string, extra: Json = {}) { super(message); this.status = status; this.code = code; this.extra = extra; }
}
const refuse = (status: number, code: string, message: string, extra?: Json): never => { throw new Refusal(status, code, message, extra); };

const parse = (body: Buffer): Json => { try { const value: unknown = JSON.parse(body.toString("utf8")); if (value !== null && typeof value === "object") return value as Json; } catch { /* below */ } return refuse(400, "unreadable", "The request could not be read."); };
const field = (body: Json, name: string, pattern = /^.{1,200}$/): string => { const value = body[name]; return typeof value === "string" && pattern.test(value) ? value : refuse(400, "unreadable", `${name} is missing or not valid.`); };
const number = (value: string | null): number => { const n = Number(value); return Number.isSafeInteger(n) && n >= 0 ? n : refuse(400, "unreadable", "A number is not valid."); };
const HEX32 = /^[0-9a-f]{32}$/; const KEY = /^[0-9a-f]{64}$/;

function checkSignature(request: Incoming, publicKey: Buffer): void {
  const [time, nonce] = [request.header("x-bm-time"), request.header("x-bm-nonce")];
  if (!/^[0-9a-f]{32}$/.test(nonce) || !isSignedBy(publicKey, requestText(request.method, request.url, time, nonce, request.body), request.header("x-bm-signature"))) refuse(401, "not_authenticated", "This computer could not be recognised.");
  const now = Math.floor(Date.now() / 1000);
  if (!(Math.abs(Number(time) - now) <= CLOCK_SECONDS)) refuse(401, "clock", "This computer's clock is wrong.", { serverTime: now });
}
async function authenticate(pool: Pool, request: Incoming): Promise<Device> {
  const deviceId = request.header("x-bm-device");
  return inTransaction(pool, async (c) => {
    const { rows } = await c.query<{ business_id: string; branch_id: string; public_key: Buffer; number_prefix: string; epoch: string; status: Device["status"] }>("SELECT * FROM find_device($1)", [deviceId]);
    const row = rows[0] ?? refuse(401, "not_authenticated", "This computer could not be recognised.");
    checkSignature(request, row.public_key);
    const fresh = await c.query("WITH old AS (DELETE FROM request_nonce WHERE seen_at < now() - interval '20 minutes') INSERT INTO request_nonce(device_id,nonce) VALUES ($1,$2) ON CONFLICT DO NOTHING", [deviceId, request.header("x-bm-nonce")]);
    if (!fresh.rowCount) refuse(401, "repeated", "This request was already used.");
    return { businessId: row.business_id, deviceId, branchId: row.branch_id, publicKey: row.public_key, numberPrefix: row.number_prefix, epoch: Number(row.epoch), status: row.status };
  });
}

const enrolled = (d: { businessId: string; deviceId: string; branchId: string; numberPrefix: string; epoch: number }): Json => ({ businessId: d.businessId, deviceId: d.deviceId, branchId: d.branchId, numberPrefix: d.numberPrefix, epoch: d.epoch });
const badCode = (): never => refuse(403, "invalid_code", "That code is wrong, was already used or has expired.");
interface Redeemed { business_id: string | null; device_id: string | null; branch_id: string | null; number_prefix: string | null; user_id: string | null }
const redeem = async (c: PoolClient, code: string, kind: string): Promise<Redeemed | undefined> => (await c.query<Redeemed>("SELECT * FROM redeem_code($1,$2)", [sha256Hex(code), kind])).rows[0];

async function enrol(pool: Pool, body: Json): Promise<Json> {
  const businessId = field(body, "businessId", HEX32);
  const device = { businessId, deviceId: field(body, "deviceId", HEX32), branchId: field(body, "branchId", HEX32), numberPrefix: field(body, "numberPrefix", /^[A-Z0-9]{1,24}$/), epoch: number(String(body["epoch"])) };
  return inTransaction(pool, async (c) => {
    if (!(await redeem(c, field(body, "code", HEX32), "enrol"))) badCode();
    // Someone else's business id shows up as a clash, never as data.
    const made = await c.query("INSERT INTO tenant(business_id,name) VALUES ($1,$2) ON CONFLICT DO NOTHING", [businessId, field(body, "businessName", /^.{1,160}$/)]);
    if (!made.rowCount) refuse(409, "already_connected", "This business is already connected. Ask for a replacement code instead.");
    await c.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,$6,'active')",
      [device.deviceId, businessId, device.branchId, Buffer.from(field(body, "publicKey", KEY), "hex"), device.numberPrefix, device.epoch]);
    return enrolled(device);
  }, businessId);
}
async function join(pool: Pool, body: Json): Promise<Json> {
  return inTransaction(pool, async (c) => {
    const code = (await redeem(c, field(body, "code", HEX32), "join")) ?? badCode();
    await enterBusiness(c, code.business_id!);
    await c.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,1,'active')",
      [code.device_id, code.business_id, code.branch_id, Buffer.from(field(body, "publicKey", KEY), "hex"), code.number_prefix]);
    return { ...enrolled({ businessId: code.business_id!, deviceId: code.device_id!, branchId: code.branch_id!, numberPrefix: code.number_prefix!, epoch: 1 }), userId: code.user_id };
  });
}
/** A restored computer takes over its own place with a new key, epoch and prefix. */
async function replace(pool: Pool, body: Json): Promise<Json> {
  const [businessId, deviceId] = [field(body, "businessId", HEX32), field(body, "deviceId", HEX32)];
  const publicKey = Buffer.from(field(body, "publicKey", KEY), "hex");
  return inTransaction(pool, async (c) => {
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
  }, businessId);
}

async function route(pool: Pool, key: ServerKey, request: Incoming, budget?: number): Promise<unknown> {
  const url = new URL(request.url, "http://service");
  const path = `${request.method} ${url.pathname}`;
  if (path === "GET /health") return inTransaction(pool, async () => ({ ok: true }));
  if (path === "GET /v1/key") return { publicKey: key.publicKey.toString("hex") };
  if (path === "POST /v1/enrol" || path === "POST /v1/join" || path === "POST /v1/replace") {
    const json = parse(request.body);
    // Proves that whoever holds the code also holds the key being registered.
    checkSignature(request, Buffer.from(field(json, "publicKey", KEY), "hex"));
    return path.endsWith("enrol") ? enrol(pool, json) : path.endsWith("join") ? join(pool, json) : replace(pool, json);
  }
  const device = await authenticate(pool, request);
  if (path === "POST /v1/events") {
    const events = parse(request.body)["events"];
    if (!Array.isArray(events) || events.length > MAX_EVENTS) return refuse(400, "unreadable", "Send up to 100 events at a time.");
    // A computer that was cut off is still heard: what it sends is set aside for the owner.
    const results = await inTransaction(pool, async (c) => {
      const verdicts = await acceptEvents(c, device, events, budget);
      await c.query("UPDATE device SET last_seen_at=now() WHERE device_id=$1", [device.deviceId]);
      return verdicts;
    }, device.businessId);
    if (device.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
    return { results };
  }
  if (device.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
  return inTransaction(pool, async (c) => {
    switch (path) {
      case "GET /v1/feed": return readFeed(c, device, number(url.searchParams.get("after")), Math.min(Math.max(number(url.searchParams.get("limit") ?? "200"), 1), 500));
      case "GET /v1/recovery":
        if (device.status !== "recovering") refuse(409, "not_recovering", "This computer is not being restored.");
        return readOwn(c, device, number(url.searchParams.get("epoch")), number(url.searchParams.get("after")));
      case "POST /v1/person": {
        // Someone with an invitation, on the computer that their branch already has.
        const { rows } = await c.query<{ user_id: string | null }>("SELECT accept_person($1,$2,$3,$4) AS user_id", [sha256Hex(field(parse(request.body), "code", HEX32)), device.businessId, device.branchId, device.deviceId]);
        return { userId: rows[0]?.user_id ?? badCode() };
      }
      case "POST /v1/recovered":
        if (parse(request.body)["epoch"] !== device.epoch) refuse(409, "wrong_epoch", "Start the recovery again.");
        await c.query("UPDATE device SET status='active' WHERE device_id=$1 AND status='recovering'", [device.deviceId]);
        return { ok: true };
      case "GET /v1/devices":
        return (await c.query<Record<string, unknown>>("SELECT device_id,branch_id,number_prefix,status,enrolled_at,last_seen_at FROM device ORDER BY enrolled_at")).rows
          .map((d) => ({ deviceId: d["device_id"], branchId: d["branch_id"], numberPrefix: d["number_prefix"], status: d["status"], enrolledAt: d["enrolled_at"], lastSeenAt: d["last_seen_at"] }));
      case "GET /v1/branches": case "GET /v1/stock": {
        // Asked for by a person, but only a computer can be recognised here. So it is
        // answered to the first one alone, and the app lets only the owner ask.
        const first = (await c.query<{ device_id: string }>("SELECT device_id FROM device ORDER BY enrolled_at, device_id LIMIT 1")).rows[0]?.device_id;
        if (first !== device.deviceId) refuse(403, "first_computer_only", "All branches are shown only on the first computer of the business.");
        const day = (name: string): string => { const value = url.searchParams.get(name) ?? ""; return /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : refuse(400, "unreadable", "A date is not valid."); };
        if (path === "GET /v1/branches") return readBranches(c, device.businessId, day("from"), day("to"));
        const products = (url.searchParams.get("products") ?? "").split(",");
        return products.length <= 100 && products.every((id) => HEX32.test(id)) ? readStock(c, device.businessId, products) : refuse(400, "unreadable", "The products are not valid.");
      }
      default: return refuse(404, "not_found", "There is nothing at this address.");
    }
  }, device.businessId);
}

/** Always an answer that the service signed, also when something went wrong. */
export async function answer(pool: Pool, key: ServerKey, request: Incoming, log: (line: string) => void, budget?: number): Promise<Answer> {
  let [status, value]: [number, unknown] = [200, undefined];
  try {
    if (request.body.length > MAX_BODY) refuse(413, "too_large", "The request is too large.");
    value = await route(pool, key, request, budget);
  } catch (error) {
    if (error instanceof Refusal) [status, value] = [error.status, { code: error.code, message: error.message, ...error.extra }];
    else {
      // Never the records themselves, only what kind of failure it was.
      log(`${request.method} ${request.url.split("?")[0]}: ${error instanceof Error ? `${error.name} ${(error as { code?: string }).code ?? ""}` : "failure"}`);
      [status, value] = [503, { code: "unavailable", message: "The service had a problem. Nothing was lost; try again." }];
    }
  }
  const body = Buffer.from(JSON.stringify(value));
  return { status, body, signature: key.sign(replyText(request.header("x-bm-nonce"), status, body)) };
}
