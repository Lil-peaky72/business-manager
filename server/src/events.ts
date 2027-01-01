// Accepting events exactly once, in order, and finding what needs a person.
import { Buffer } from "node:buffer";
import { randomBytes } from "node:crypto";
import type { PoolClient } from "pg";
import { isSignedBy, sha256Hex } from "./crypto.ts";

export interface Device { businessId: string; deviceId: string; branchId: string; publicKey: Buffer; numberPrefix: string; epoch: number; status: "active" | "recovering" | "revoked" }
export interface WireEvent { eventId: string; streamId: string; epoch: number; seq: number; type: string; schemaVersion: number; occurredAt: string; payload: string; payloadHash: string; signature: string }
type Json = Record<string, unknown>;
interface Row { t: string; r: Json }
interface Payload { rows: Row[]; sets?: { role_permission?: Json[] }; actor?: string | null; command?: Json }
export interface Exception { id: string; kind: string; table?: string; rowId?: string; mine?: Json | undefined; theirs?: Json | undefined; [key: string]: unknown }
export interface Verdict { eventId: string; result: "accepted" | "accepted_with_exception" | "duplicate" | "waiting" | "quarantined"; expectedSeq?: number; exceptions?: Exception[]; reason?: string }

const PAYLOAD_VERSION = 1;
/** A long batch is answered in part, and the computer sends the rest again. So a slow
 *  connection to the database never ends in an answer that comes too late. */
const BUDGET_MS = 20_000;
const SHARED = new Set(["business", "branch", "app_user", "role", "employee", "user_role", "user_role_removal", "unit", "category", "product", "product_unit", "price", "location", "customer", "supplier", "supplier_contact", "expense_category", "notice"]);
const BRANCH = new Set([
  "stock_document", "stock_document_line", "stock_transfer", "stock_transfer_line", "stock_transfer_receipt", "stock_transfer_receipt_line", "sale", "sale_line", "sale_return", "sale_return_line",
  "payment", "payment_reversal", "customer_credit", "allocation", "customer_opening", "customer_opening_reversal", "opening_allocation", "purchase_order", "purchase_order_line", "goods_receipt", "goods_receipt_line", "goods_receipt_reversal", "supplier_invoice",
  "supplier_invoice_line", "supplier_invoice_reversal", "supplier_return", "supplier_return_line", "supplier_payment", "supplier_payment_reversal", "supplier_credit", "supplier_allocation",
  "money_account", "cash_shift", "cash_document", "cash_count", "cash_entry", "stock_movement", "audit_log",
]);
const lower = (value: unknown): string => String(value ?? "").trim().toLowerCase();
/** Must match the unique indexes of the app's own database. */
const NAMES: Record<string, (row: Json) => string> = {
  branch: (r) => String(r["code"]), role: (r) => String(r["name"]), employee: (r) => String(r["employee_number"]), app_user: (r) => lower(r["login"]), unit: (r) => lower(r["name"]),
  category: (r) => `${String(r["parent_id"] ?? "")}/${lower(r["name"])}`, product: (r) => lower(r["sku"]), location: (r) => `${String(r["branch_id"])}/${lower(r["name"])}`, expense_category: (r) => lower(r["name"]),
};

/** Refuses the whole event; it is set aside, not applied. */
class Untrusted extends Error {}
const newId = (): string => randomBytes(16).toString("hex");
/** Same content whatever the order of its keys. */
const canonical = (value: unknown): string =>
  Array.isArray(value) ? `[${value.map(canonical).join(",")}]`
  : value !== null && typeof value === "object" ? `{${Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, v]) => `${JSON.stringify(k)}:${canonical(v)}`).join(",")}}`
  : JSON.stringify(value);

const eventText = (businessId: string, e: WireEvent): string =>
  ["BM-EVENT-1", businessId, e.streamId, e.epoch, e.seq, e.eventId, e.type, e.schemaVersion, e.occurredAt, e.payloadHash].join("\n");

function isWireEvent(value: unknown): value is WireEvent {
  if (value === null || typeof value !== "object") return false;
  const e = value as Json;
  return ["eventId", "streamId", "type", "occurredAt", "payload", "payloadHash", "signature"].every((k) => typeof e[k] === "string")
    && ["epoch", "seq", "schemaVersion"].every((k) => Number.isSafeInteger(e[k])) && /^[0-9a-f]{32}$/.test(e["eventId"] as string);
}

function readPayload(event: WireEvent, businessId: string): Payload {
  let payload: Payload;
  try { payload = JSON.parse(event.payload) as Payload; } catch { throw new Untrusted("unreadable"); }
  if (!Array.isArray(payload.rows)) throw new Untrusted("unreadable");
  for (const row of payload.rows) {
    if (row === null || typeof row !== "object" || row.r === null || typeof row.r !== "object" || !(SHARED.has(row.t) || BRANCH.has(row.t) || row.t === "role_permission")) throw new Untrusted("unknown_table");
    if ((row.t === "business" ? row.r["id"] : row.r["business_id"]) !== businessId) throw new Untrusted("another_business");
    if (row.t !== "role_permission" && typeof row.r["id"] !== "string") throw new Untrusted("unreadable");
    if ("password_hash" in row.r) throw new Untrusted("secret");
  }
  for (const row of payload.sets?.role_permission ?? []) if (row["business_id"] !== businessId) throw new Untrusted("another_business");
  return payload;
}

interface Stored { version: string | null; writer: string; data: Json }
interface Held { table: string; rowId: string; mine: Json }
/** One event at a time. What it needs is read at once, and what it changes is written at
 *  once at the end, so nothing has to be undone when the event turns out to be untrusted. */
interface Context {
  client: PoolClient; device: Device; event: WireEvent; exceptions: Exception[]; shared: Row[]; sets?: { role_permission: Json[] };
  known: Map<string, Stored>; changed: Map<string, { table: string; id: string; data: Json }>;
  /** Records that wait for a person's decision, and what this event adds to them. */
  waiting: Set<string>; joined: Map<string, Held>; raised: { exception: Exception; held: Held | undefined }[];
  /** Who holds a name, which name a record holds, and the records whose name changed. */
  holders: Map<string, string>; names: Map<string, string>; renamed: Map<string, { table: string; id: string; name: string }>;
  moved: Map<string, { location: string; product: string; quantity: bigint }>;
}
const at = (table: string, id: string): string => `${table}/${id}`;

async function stored(c: PoolClient, businessId: string, table: string, id: string): Promise<Stored | undefined> {
  return (await c.query<Stored>("SELECT version, writer, data FROM entity WHERE business_id=$1 AND table_name=$2 AND row_id=$3", [businessId, table, id])).rows[0];
}
async function store(c: PoolClient, businessId: string, table: string, id: string, data: Json, writer: string, eventId: string): Promise<void> {
  await c.query(
    `INSERT INTO entity(business_id,table_name,row_id,version,branch_id,writer,data,event_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
     ON CONFLICT (business_id,table_name,row_id) DO UPDATE SET version=$4,branch_id=$5,writer=$6,data=$7,event_id=$8`,
    [businessId, table, id, data["version"] ?? null, data["branch_id"] ?? null, writer, JSON.stringify(data), eventId]);
}
/** Reads everything about the rows of an event in one or two questions. */
async function open(c: PoolClient, device: Device, event: WireEvent, rows: Row[]): Promise<Context> {
  const x: Context = { client: c, device, event, exceptions: [], shared: [], known: new Map(), changed: new Map(), waiting: new Set(), joined: new Map(), raised: [], holders: new Map(), names: new Map(), renamed: new Map(), moved: new Map() };
  const own = rows.filter((row) => row.t !== "role_permission");
  if (!own.length) return x;
  const [tables, ids] = [own.map((row) => row.t), own.map((row) => String(row.r["id"]))];
  const known = await c.query<Stored & { table_name: string; row_id: string }>("SELECT table_name,row_id,version,writer,data FROM entity WHERE business_id=$1 AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))", [device.businessId, tables, ids]);
  for (const row of known.rows) x.known.set(at(row.table_name, row.row_id), row);
  if (!own.some((row) => SHARED.has(row.t))) return x;
  const names = own.map((row) => NAMES[row.t]?.(row.r) ?? "");
  const more = await c.query<{ held: boolean; table_name: string; row_id: string; name: string }>(
    `SELECT false AS held,table_name,row_id,name FROM entity_name WHERE business_id=$1 AND ((table_name,name) IN (SELECT * FROM unnest($2::text[],$4::text[])) OR (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[])))
     UNION ALL SELECT true,table_name,row_id,'' FROM exception WHERE business_id=$1 AND state='open' AND mine IS NOT NULL AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))`, [device.businessId, tables, ids, names]);
  for (const row of more.rows) {
    if (row.held) x.waiting.add(at(row.table_name, row.row_id));
    else { x.holders.set(at(row.table_name, row.name), row.row_id); x.names.set(at(row.table_name, row.row_id), row.name); }
  }
  return x;
}
/** Writes what the event changed. */
async function close(x: Context): Promise<void> {
  const { client: c, device: { businessId }, event } = x;
  if (x.changed.size) {
    const rows = [...x.changed.values()];
    await c.query(
      `INSERT INTO entity(business_id,table_name,row_id,version,branch_id,writer,data,event_id)
       SELECT $1,t,i,v,b,$6,d::jsonb,$7 FROM unnest($2::text[],$3::text[],$4::bigint[],$5::text[],$8::text[]) AS n(t,i,v,b,d)
       ON CONFLICT (business_id,table_name,row_id) DO UPDATE SET version=excluded.version,branch_id=excluded.branch_id,writer=excluded.writer,data=excluded.data,event_id=excluded.event_id`,
      [businessId, rows.map((r) => r.table), rows.map((r) => r.id), rows.map((r) => r.data["version"] ?? null), rows.map((r) => r.data["branch_id"] ?? null), event.streamId, event.eventId, rows.map((r) => JSON.stringify(r.data))]);
  }
  if (x.renamed.size) {
    const rows = [...x.renamed.values()];
    await c.query("DELETE FROM entity_name WHERE business_id=$1 AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))", [businessId, rows.map((r) => r.table), rows.map((r) => r.id)]);
    await c.query("INSERT INTO entity_name(business_id,table_name,name,row_id) SELECT $1,* FROM unnest($2::text[],$3::text[],$4::text[])", [businessId, rows.map((r) => r.table), rows.map((r) => r.name), rows.map((r) => r.id)]);
  }
  if (x.moved.size) {
    const rows = [...x.moved.values()];
    const { rows: now } = await c.query<{ location_id: string; product_id: string; on_hand: string }>(
      `INSERT INTO stock(business_id,location_id,product_id,on_hand) SELECT $1,* FROM unnest($2::text[],$3::text[],$4::bigint[])
       ON CONFLICT (business_id,location_id,product_id) DO UPDATE SET on_hand=stock.on_hand+excluded.on_hand RETURNING location_id,product_id,on_hand`,
      [businessId, rows.map((r) => r.location), rows.map((r) => r.product), rows.map((r) => String(r.quantity))]);
    for (const row of now) if (Number(row.on_hand) < 0) raise(x, { kind: "stock_negative", locationId: row.location_id, productId: row.product_id, onHand: row.on_hand });
  }
  for (const held of x.joined.values()) await c.query("UPDATE exception SET mine=$4 WHERE business_id=$1 AND table_name=$2 AND row_id=$3 AND state='open' AND mine IS NOT NULL", [businessId, held.table, held.rowId, JSON.stringify(held.mine)]);
}
async function writeRaised(x: Context): Promise<void> {
  for (const { exception, held } of x.raised.splice(0)) await x.client.query(
    "INSERT INTO exception(id,business_id,event_id,stream_id,kind,table_name,row_id,mine,detail) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    [exception.id, x.device.businessId, x.event.eventId, x.event.streamId, exception.kind, held?.table ?? null, held?.rowId ?? null, held ? JSON.stringify(held.mine) : null, JSON.stringify(exception)]);
}
/** Claims the row's unique name. `false` when another record holds it. */
function claimName(x: Context, table: string, id: string, data: Json): boolean {
  const nameOf = NAMES[table];
  if (!nameOf) return true;
  const name = nameOf(data);
  const holder = x.holders.get(at(table, name));
  if (holder === id) return true;
  if (holder !== undefined) return false;
  const before = x.names.get(at(table, id));
  if (before !== undefined) x.holders.delete(at(table, before));
  x.holders.set(at(table, name), id); x.names.set(at(table, id), name);
  x.renamed.set(at(table, id), { table, id, name });
  return true;
}

function raise(x: Context, exception: Omit<Exception, "id">, held?: Held): void {
  const full: Exception = { ...exception, id: newId(), kind: String(exception["kind"]) };
  x.raised.push({ exception: full, held });
  if (held) x.waiting.add(at(held.table, held.rowId));
  x.exceptions.push(full);
}

/** A record every branch may see. Two people's edits are never merged or
 *  overwritten silently: the second one waits for a decision. */
function applyShared(x: Context, row: Row): void {
  const { event } = x;
  const id = String(row.r["id"]);
  const current = x.known.get(at(row.t, id));
  if (current && canonical(current.data) === canonical(row.r)) return;
  // While a decision is open, later edits of the same record join it.
  if (x.waiting.has(at(row.t, id))) {
    const mine = { table: row.t, rowId: id, mine: row.r };
    const raised = x.raised.find(({ held }) => held?.table === row.t && held.rowId === id);
    if (raised) raised.held = mine; else x.joined.set(at(row.t, id), mine);
    return;
  }
  if (current) {
    const version = Number(row.r["version"]);
    const mayReplace = current.version !== null
      ? version > Number(current.version) && (current.writer === event.streamId || version === Number(current.version) + 1)
      : current.writer === event.streamId;
    if (!mayReplace) return raise(x, { kind: "edited_elsewhere", table: row.t, rowId: id, mine: row.r, theirs: current.data }, { table: row.t, rowId: id, mine: row.r });
  }
  if (!claimName(x, row.t, id, row.r)) return raise(x, { kind: "name_taken", table: row.t, rowId: id, mine: row.r }, { table: row.t, rowId: id, mine: row.r });
  change(x, row.t, id, row.r);
  x.shared.push(row);
}
function change(x: Context, table: string, id: string, data: Json): void {
  x.changed.set(at(table, id), { table, id, data });
  x.known.set(at(table, id), { version: data["version"] === undefined || data["version"] === null ? null : String(data["version"]), writer: x.event.streamId, data });
}

/** A fact of one branch. Only its own computer may write it. */
async function applyFact(x: Context, row: Row): Promise<void> {
  const { client: c, device, event } = x;
  const id = String(row.r["id"]);
  const branch = row.r["branch_id"];
  if (typeof branch === "string" && branch !== device.branchId && row.t !== "audit_log") {
    // The first computer may hold several branches' past when it connects.
    if (event.type !== "baseline") throw new Untrusted("another_branch");
    const other = await c.query("SELECT 1 FROM device WHERE business_id=$1 AND branch_id=$2 AND device_id<>$3", [device.businessId, branch, device.deviceId]);
    if (other.rowCount) throw new Untrusted("another_branch");
  }
  const current = x.known.get(at(row.t, id));
  if (current && current.writer !== event.streamId) throw new Untrusted("another_branch");
  change(x, row.t, id, row.r);
  if (row.t === "stock_movement" && !current) {
    const [location, product] = [String(row.r["location_id"]), String(row.r["product_id"])];
    const moved = x.moved.get(`${location}/${product}`) ?? { location, product, quantity: 0n };
    if (!Number.isSafeInteger(row.r["qty_base"])) throw new Untrusted("unreadable");
    moved.quantity += BigInt(row.r["qty_base"] as number);
    x.moved.set(`${location}/${product}`, moved);
  }
}

/** Branches cannot see each other's credit sales while apart, so a limit can be
 *  passed honestly. The sale stands; the owner is told. */
async function checkCredit(x: Context, sale: Json): Promise<void> {
  const customer = sale["customer_id"];
  if (typeof customer !== "string") return;
  const { rows } = await x.client.query<{ credit_limit: string | null; owed: string }>(
    `WITH sales AS (SELECT row_id, (data->>'total_minor')::bigint AS total FROM entity
                    WHERE business_id=$1 AND table_name='sale' AND data->>'customer_id'=$2 AND data->>'status'='posted'
                    UNION ALL SELECT o.row_id, (o.data->>'amount_minor')::bigint FROM entity o
                    WHERE o.business_id=$1 AND o.table_name='customer_opening' AND o.data->>'customer_id'=$2
                      AND NOT EXISTS (SELECT 1 FROM entity r WHERE r.business_id=$1 AND r.table_name='customer_opening_reversal' AND r.data->>'opening_id'=o.row_id)),
          settled AS (SELECT COALESCE(sum((a.data->>'amount_minor')::bigint),0) AS amount FROM entity a JOIN sales s ON s.row_id=COALESCE(a.data->>'sale_id',a.data->>'opening_id')
                      WHERE a.business_id=$1 AND a.table_name IN ('allocation','opening_allocation')
                        AND NOT EXISTS (SELECT 1 FROM entity v WHERE v.business_id=$1 AND v.table_name='payment_reversal' AND v.data->>'payment_id'=a.data->>'payment_id'))
     SELECT (SELECT data->>'credit_limit_minor' FROM entity WHERE business_id=$1 AND table_name='customer' AND row_id=$2) AS credit_limit,
            (SELECT COALESCE(sum(total),0) FROM sales)-(SELECT amount FROM settled) AS owed`, [x.device.businessId, customer]);
  const found = rows[0];
  if (found?.credit_limit != null && BigInt(found.owed) > BigInt(found.credit_limit)) {
    raise(x, { kind: "over_credit_limit", customerId: customer, saleNumber: sale["doc_number"], owedMinor: found.owed, limitMinor: found.credit_limit });
  }
}

async function runCommand(x: Context, command: Json, actor: string | null | undefined): Promise<void> {
  const { client: c, device: { businessId, deviceId }, event } = x;
  const owner = (await stored(c, businessId, "business", businessId))?.data["owner_user_id"];
  const text = (key: string): string => { const value = command[key]; if (typeof value !== "string" || !value) throw new Untrusted("unreadable"); return value; };
  if (event.type === "device.invited" || event.type === "device.revoked" || event.type === "person.invited") {
    if (!owner || actor !== owner) throw new Untrusted("not_the_owner");
  }
  if (event.type === "device.invited") {
    const branch = text("branchId");
    const taken = await c.query("SELECT 1 FROM device WHERE business_id=$1 AND ((branch_id=$2 AND status<>'revoked') OR number_prefix=$3)", [businessId, branch, text("numberPrefix")]);
    // Records kept by one computer cannot be continued by another without a handover.
    const history = await c.query("SELECT 1 FROM entity WHERE business_id=$1 AND branch_id=$2 AND table_name IN ('stock_movement','cash_entry','sale') LIMIT 1", [businessId, branch]);
    if (taken.rowCount || history.rowCount) return raise(x, { kind: "invitation_refused", branchId: branch, why: taken.rowCount ? "branch_or_prefix_in_use" : "branch_has_records" });
    await c.query(
      `INSERT INTO enrolment_code(code_hash,kind,business_id,device_id,branch_id,number_prefix,expires_at,user_id) VALUES ($1,'join',$2,$3,$4,$5,LEAST($6::timestamptz, now()+interval '2 days'),$7)`,
      // Without a person it came from an older version of the app, which then refuses it itself.
      [text("codeHash"), businessId, text("deviceId"), branch, text("numberPrefix"), text("expiresAt"), typeof command["userId"] === "string" ? command["userId"] : null]);
  } else if (event.type === "person.invited") {
    const [branch, person] = [text("branchId"), text("userId")];
    if (!(await stored(c, businessId, "app_user", person))) throw new Untrusted("unknown_person");
    await c.query(
      `INSERT INTO enrolment_code(code_hash,kind,business_id,branch_id,expires_at,user_id) VALUES ($1,'person',$2,$3,LEAST($4::timestamptz, now()+interval '2 days'),$5)`,
      [text("codeHash"), businessId, branch, text("expiresAt"), person]);
  } else if (event.type === "device.revoked") {
    if (text("deviceId") === deviceId) throw new Untrusted("unreadable");
    await c.query("UPDATE device SET status='revoked',revoked_at=now() WHERE business_id=$1 AND device_id=$2", [businessId, text("deviceId")]);
  } else if (event.type === "sync.resolved") {
    await decide(x, text("exceptionId"), text("keep"), command);
  } else throw new Untrusted("unknown_command");
}

/** The same as `claimName`, for one record outside an event's own rows. */
async function claimNameNow(c: PoolClient, businessId: string, table: string, id: string, data: Json): Promise<boolean> {
  const nameOf = NAMES[table];
  if (!nameOf) return true;
  const name = nameOf(data);
  const holder = (await c.query<{ row_id: string }>("SELECT row_id FROM entity_name WHERE business_id=$1 AND table_name=$2 AND name=$3", [businessId, table, name])).rows[0];
  if (holder && holder.row_id !== id) return false;
  await c.query("DELETE FROM entity_name WHERE business_id=$1 AND table_name=$2 AND row_id=$3", [businessId, table, id]);
  await c.query("INSERT INTO entity_name(business_id,table_name,name,row_id) VALUES ($1,$2,$3,$4)", [businessId, table, name, id]);
  return true;
}

/** Publishes the chosen version to every computer as a new event. */
async function decide(x: Context, id: string, keep: string, command: Json): Promise<void> {
  const { client: c, device: { businessId } } = x;
  const { rows } = await c.query<{ kind: string; table_name: string | null; row_id: string | null; mine: Json | null }>(
    "UPDATE exception SET state='resolved',resolved_at=now(),resolution=$3 WHERE business_id=$1 AND id=$2 AND state='open' RETURNING kind,table_name,row_id,mine", [businessId, id, JSON.stringify(command)]);
  const found = rows[0];
  if (!found?.table_name || !found.row_id || !found.mine) return;
  const current = await stored(c, businessId, found.table_name, found.row_id);
  const chosen: Json | undefined = keep === "mine" ? found.mine : current?.data;
  if (!chosen) return;
  const version: Json = found.mine["version"] === undefined ? {} : { version: Math.max(Number(found.mine["version"]), Number(current?.version ?? 0)) + 1 };
  const decided: Json = { ...chosen, ...version };
  if (!(await claimNameNow(c, businessId, found.table_name, found.row_id, decided))) return raise(x, { kind: "name_taken", table: found.table_name, rowId: found.row_id, mine: found.mine }, { table: found.table_name, rowId: found.row_id, mine: found.mine });
  const writer = keep === "mine" ? x.event.streamId : current?.writer ?? x.event.streamId;
  const eventId = newId();
  await store(c, businessId, found.table_name, found.row_id, decided, writer, eventId);
  const position = await nextPosition(c, businessId);
  const payload = JSON.stringify(found.table_name === "role_permission" ? { rows: [], sets: { role_permission: decided["set"] } } : { rows: [{ t: found.table_name, r: decided }] });
  await c.query(
    `INSERT INTO event(business_id,event_id,position,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature,shared,decided)
     VALUES ($1,$2,$3,'service',1,$4,'sync.decided',$5,$6,$7,$8,'',$9,true)`,
    [businessId, eventId, position, position, PAYLOAD_VERSION, new Date().toISOString(), payload, sha256Hex(payload), payload]);
}

const nextPosition = async (c: PoolClient, businessId: string): Promise<string> =>
  (await c.query<{ position: string }>("UPDATE tenant SET position=position+1 WHERE business_id=$1 RETURNING position", [businessId])).rows[0]!.position;

async function setAside(c: PoolClient, device: Device, event: Partial<WireEvent>, reason: string): Promise<Verdict> {
  const body = JSON.stringify(event);
  await c.query("INSERT INTO quarantine(business_id,device_id,event_id,reason,body,body_hash) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
    [device.businessId, device.deviceId, String(event.eventId ?? ""), reason, body, sha256Hex(body)]);
  return { eventId: String(event.eventId ?? ""), result: "quarantined", reason };
}

/** Accepts a batch, or its first part. The caller commits before anything is acknowledged. */
export async function acceptEvents(c: PoolClient, device: Device, events: unknown[], budget = BUDGET_MS): Promise<Verdict[]> {
  const started = Date.now();
  // One batch at a time per business, so positions and checks see everything before them.
  await c.query("SELECT 1 FROM tenant WHERE business_id=$1 FOR UPDATE", [device.businessId]);
  const wired = events.filter(isWireEvent);
  interface Known { event_id: string; payload_hash: string; place: string }
  const placeOf = (e: { streamId: string; epoch: number; seq: number }): string => `${e.streamId}/${e.epoch}/${e.seq}`;
  const before: Known[] = wired.length ? (await c.query<{ event_id: string; payload_hash: string; stream_id: string; epoch: string; seq: string }>(
    "SELECT event_id,payload_hash,stream_id,epoch,seq FROM event WHERE business_id=$1 AND (event_id=ANY($2) OR (stream_id=$3 AND (epoch,seq) IN (SELECT * FROM unnest($4::bigint[],$5::bigint[]))))",
    [device.businessId, wired.map((e) => e.eventId), device.deviceId, wired.map((e) => e.epoch), wired.map((e) => e.seq)])).rows.map((e) => ({ event_id: e.event_id, payload_hash: e.payload_hash, place: `${e.stream_id}/${e.epoch}/${e.seq}` })) : [];
  const verdicts: Verdict[] = [];
  let expected: number | undefined;
  for (const candidate of events) {
    if (verdicts.length && Date.now() - started > budget) break;
    if (!isWireEvent(candidate)) { verdicts.push(await setAside(c, device, (candidate ?? {}) as Partial<WireEvent>, "unreadable")); continue; }
    const event = candidate;
    const bad = event.streamId !== device.deviceId ? "wrong_stream" : event.schemaVersion !== PAYLOAD_VERSION ? "unknown_version"
      : sha256Hex(event.payload) !== event.payloadHash ? "altered" : !isSignedBy(device.publicKey, eventText(device.businessId, event), event.signature) ? "bad_signature" : undefined;
    if (bad) { verdicts.push(await setAside(c, device, event, bad)); continue; }
    if (device.status === "revoked") { verdicts.push(await setAside(c, device, event, "device_revoked")); continue; }
    const known = before.filter((e) => e.event_id === event.eventId || e.place === placeOf(event));
    if (known.length) {
      const same = known.length === 1 && known[0]!.event_id === event.eventId && known[0]!.payload_hash === event.payloadHash;
      verdicts.push(same ? { eventId: event.eventId, result: "duplicate" } : await setAside(c, device, event, "altered"));
      continue;
    }
    // While recovering, only what the old copy still held is accepted.
    if (event.epoch !== (device.status === "recovering" ? device.epoch - 1 : device.epoch)) { verdicts.push(await setAside(c, device, event, "wrong_epoch")); continue; }
    expected ??= Number((await c.query<{ next: string }>("SELECT COALESCE(max(seq),0)+1 AS next FROM event WHERE business_id=$1 AND stream_id=$2 AND epoch=$3", [device.businessId, event.streamId, event.epoch])).rows[0]!.next);
    if (event.seq !== expected) { verdicts.push({ eventId: event.eventId, result: "waiting", expectedSeq: expected }); continue; }
    let x: Context;
    let saved = false;
    try {
      const payload = readPayload(event, device.businessId);
      x = await open(c, device, event, payload.rows);
      for (const row of payload.rows) {
        if (row.t === "role_permission") continue;
        if (SHARED.has(row.t)) applyShared(x, row); else await applyFact(x, row);
      }
      // Commands are the only part that can turn out to be untrusted after something was written.
      if (payload.command) { await c.query("SAVEPOINT one_event"); saved = true; }
      await close(x);
      for (const row of payload.rows) if (row.t === "sale" && row.r["status"] === "posted" && event.type !== "baseline") await checkCredit(x, row.r);
      const permissions = payload.sets?.role_permission ?? (payload.rows.some((row) => row.t === "role_permission") ? payload.rows.filter((row) => row.t === "role_permission").map((row) => row.r) : undefined);
      if (permissions) {
        const row = { id: "all", business_id: device.businessId, set: permissions };
        const current = await stored(c, device.businessId, "role_permission", "all");
        const joined = await c.query("UPDATE exception SET mine=$2 WHERE business_id=$1 AND table_name='role_permission' AND state='open' AND mine IS NOT NULL", [device.businessId, JSON.stringify(row)]);
        if (joined.rowCount) { /* joins the decision already waiting */ }
        else if (current && current.writer !== event.streamId) raise(x, { kind: "edited_elsewhere", table: "role_permission", rowId: "all" }, { table: "role_permission", rowId: "all", mine: row });
        else { await store(c, device.businessId, "role_permission", "all", row, event.streamId, event.eventId); x.sets = { role_permission: permissions }; }
      }
      if (payload.command) await runCommand(x, payload.command, payload.actor);
    } catch (error) {
      if (!(error instanceof Untrusted)) throw error;
      if (saved) await c.query("ROLLBACK TO SAVEPOINT one_event");
      verdicts.push(await setAside(c, device, event, error.message));
      continue;
    }
    await writeRaised(x);
    const shared = x.shared.length || x.sets ? JSON.stringify({ rows: x.shared, ...(x.sets ? { sets: x.sets } : {}) }) : null;
    await c.query(
      `WITH next AS (UPDATE tenant SET position=position+1 WHERE business_id=$1 RETURNING position)
       INSERT INTO event(business_id,event_id,position,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature,shared)
       SELECT $1,$2,next.position,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::jsonb FROM next`,
      [device.businessId, event.eventId, event.streamId, event.epoch, event.seq, event.type, event.schemaVersion, event.occurredAt, event.payload, event.payloadHash, event.signature, shared]);
    before.push({ event_id: event.eventId, payload_hash: event.payloadHash, place: placeOf(event) });
    expected += 1;
    verdicts.push(x.exceptions.length ? { eventId: event.eventId, result: "accepted_with_exception", exceptions: x.exceptions } : { eventId: event.eventId, result: "accepted" });
  }
  return verdicts;
}

/** Shared records other computers changed, and every decision, in order. */
export async function readFeed(c: PoolClient, device: Device, after: number, limit: number): Promise<{ events: Json[]; position: number; more: boolean }> {
  const top = Number((await c.query<{ position: string }>("SELECT position FROM tenant WHERE business_id=$1", [device.businessId])).rows[0]!.position);
  const { rows } = await c.query<{ position: string; event_id: string; stream_id: string; epoch: string; seq: string; shared: Json; decided: boolean }>(
    `SELECT position,event_id,stream_id,epoch,seq,shared,decided FROM event
     WHERE business_id=$1 AND position>$2 AND position<=$3 AND shared IS NOT NULL AND (stream_id<>$4 OR decided) ORDER BY position LIMIT $5`,
    [device.businessId, after, top, device.deviceId, limit + 1]);
  const more = rows.length > limit;
  const page = rows.slice(0, limit);
  return {
    events: page.map((e) => ({ position: Number(e.position), eventId: e.event_id, streamId: e.stream_id, epoch: Number(e.epoch), seq: Number(e.seq), decided: e.decided, payload: e.shared })),
    position: more ? Number(page.at(-1)!.position) : Math.max(top, after), more,
  };
}

/** A computer's own events, for bringing a restored copy up to date. */
export async function readOwn(c: PoolClient, device: Device, epoch: number, after: number): Promise<{ events: WireEvent[]; more: boolean }> {
  const { rows } = await c.query<Record<string, string>>(
    "SELECT event_id,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature FROM event WHERE business_id=$1 AND stream_id=$2 AND epoch=$3 AND seq>$4 ORDER BY seq LIMIT 101",
    [device.businessId, device.deviceId, epoch, after]);
  return {
    events: rows.slice(0, 100).map((e) => ({ eventId: e["event_id"]!, streamId: e["stream_id"]!, epoch: Number(e["epoch"]), seq: Number(e["seq"]), type: e["type"]!, schemaVersion: Number(e["schema_version"]), occurredAt: e["occurred_at"]!, payload: e["payload"]!, payloadHash: e["payload_hash"]!, signature: e["signature"]! })),
    more: rows.length > 100,
  };
}
