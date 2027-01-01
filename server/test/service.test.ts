import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { sha256Hex } from "../src/crypto.ts";
import { inTransaction } from "../src/database.ts";
import { acceptEvents, type Device } from "../src/events.ts";
import { Computer, id, issue, keyId, world, type World } from "./helper.ts";

let w: World;
before(async () => { w = await world(); });
after(async () => { await w.close(); });

const kinds = (list: { kind: string }[]): string[] => list.map((e) => e.kind);
const stockRow = (c: Computer, quantity: number, location = "store", product = "soda") => c.row("stock_movement", { id: id(), branch_id: c.branchId, location_id: location, product_id: product, qty_base: quantity });

describe("delivery", () => {
  it("accepts an event once, however often and in whatever order it arrives", async () => {
    const a = await new Computer(w).enrol();
    const [one, two, three] = [a.event("stock.receipt_posted", [stockRow(a, 10)]), a.event("sale.posted", [stockRow(a, -4)]), a.event("sale.posted", [stockRow(a, -1)])];
    const early = await a.send([three, one]);
    assert.deepEqual(early.map((v) => [v.result, v.expectedSeq]), [["waiting", one.seq], ["accepted", undefined]]);
    assert.deepEqual((await a.send([one, two, three])).map((v) => v.result), ["duplicate", "accepted", "accepted"]);
    assert.deepEqual((await Promise.all([a.send([two]), a.send([three]), a.send([one, two])])).flat().map((v) => v.result), Array(4).fill("duplicate"));
    assert.equal(await stockOf(a, "store", "soda"), 5);
  });

  it("sets aside anything altered, forged or numbered twice, and keeps it", async () => {
    const a = await new Computer(w).enrol();
    const good = a.event("change", [stockRow(a, 1)]);
    await a.accepted([good]);
    const changed = a.resign({ ...good, payload: good.payload.replace(":1}", ":9}") });
    assert.deepEqual((await a.send([changed])).map((v) => [v.result, v.reason]), [["quarantined", "altered"]]);
    const payload = good.payload.replace(":1}", ":9}");
    const rewritten = a.resign({ ...good, payload, payloadHash: sha256Hex(payload) });
    assert.equal((await a.send([rewritten]))[0]!.reason, "altered");
    const reused = a.event("change", [stockRow(a, 5)], {}, { seq: good.seq });
    assert.equal((await a.send([reused]))[0]!.reason, "altered");
    const next = a.event("change", [stockRow(a, 5)]);
    assert.equal((await a.send([{ ...next, signature: "0".repeat(128) }]))[0]!.reason, "bad_signature");
    assert.equal((await a.send([a.resign({ ...next, epoch: 7 })]))[0]!.reason, "wrong_epoch");
    assert.equal((await a.send(["nonsense"]))[0]!.reason, "unreadable");
    // The real one still goes through, and nothing false was counted.
    await a.accepted([next]);
    assert.equal(await stockOf(a, "store", "soda"), 6);
    assert.ok(await countAside(a) >= 6);
  });

  it("refuses secrets, unknown tables, another business and another branch", async () => {
    const a = await new Computer(w).enrol();
    const attempts = [
      [a.row("app_user", { id: id(), login: "x", password_hash: "$argon2" }), "secret"], [a.row("user_auth", { id: id() }), "unknown_table"],
      [{ t: "sale", r: { id: id(), business_id: id(), branch_id: a.branchId } }, "another_business"], [a.row("sale", { id: id(), branch_id: id() }), "another_branch"],
    ] as const;
    for (const [row, reason] of attempts) {
      const event = a.event("change", [row]); a.seq -= 1;
      assert.equal((await a.send([event]))[0]!.reason, reason);
    }
    await a.accepted([a.event("change", [stockRow(a, 1)])]);
  });
});

describe("long batches", () => {
  it("answers in part when the time is up, and takes the rest later", async () => {
    const a = await new Computer(w).enrol();
    const events = [1, 2, 3].map(() => a.event("change", [stockRow(a, 1)]));
    const device: Device = { businessId: a.businessId, deviceId: a.deviceId, branchId: a.branchId, publicKey: Buffer.from(a.publicKey, "hex"), numberPrefix: "MAIN", epoch: 1, status: "active" };
    assert.deepEqual((await inTransaction(w.app, (c) => acceptEvents(c, device, events, -1), a.businessId)).map((v) => v.result), ["accepted"]);
    assert.deepEqual((await a.send(events)).map((v) => v.result), ["duplicate", "accepted", "accepted"]);
    assert.equal(await stockOf(a, "store", "soda"), 3);
  });

  it("writes nothing of an event it cannot trust, with or without a command", async () => {
    const a = await new Computer(w).enrol();
    const unit = (name: string) => a.row("unit", { id: id(), name });
    const foreign = a.row("sale", { id: id(), branch_id: id() });
    for (const extra of [{}, { command: { codeHash: "x" } }]) {
      const bad = a.event("change", [unit("Box"), stockRow(a, 7), foreign], extra); a.seq -= 1;
      assert.equal((await a.send([bad]))[0]!.reason, "another_branch");
    }
    const command = a.event("nonsense", [unit("Box"), stockRow(a, 7)], { command: { codeHash: "x" } }); a.seq -= 1;
    assert.equal((await a.send([command]))[0]!.reason, "unknown_command");
    await a.accepted([a.event("change", [unit("box"), stockRow(a, 2)])]);
    assert.equal(await stockOf(a, "store", "soda"), 2);
  });

  it("lets one event swap names, and move the same product twice", async () => {
    const a = await new Computer(w).enrol();
    const product = (row: string, sku: string, version: number) => a.row("product", { id: row, sku, version });
    const [one, two] = [id(), id()];
    await a.accepted([a.event("product.created", [product(one, "A", 1), product(two, "B", 1)])]);
    await a.accepted([a.event("change", [product(one, "C", 2), product(two, "A", 2), stockRow(a, 5), stockRow(a, -2)])]);
    assert.equal(await stockOf(a, "store", "soda"), 3);
    assert.deepEqual(kinds(await a.exceptions([a.event("product.created", [product(id(), "a", 1)])])), ["name_taken"]);
    await a.accepted([a.event("product.created", [product(id(), "B", 1)])]);
  });
});

describe("all branches", () => {
  it("shows the first computer what every branch sold and holds, and no other computer", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const [soda, shopA, shopB, cash, phone] = [id(), id(), id(), id(), id()];
    const sale = (c: Computer, total: number, date: string, status = "posted") => c.row("sale", { id: id(), branch_id: c.branchId, status, total_minor: total, business_date: date, closed_at: `${date}T09:00:00.000Z` });
    const entry = (c: Computer, account: string, amount: number) => c.row("cash_entry", { id: id(), branch_id: c.branchId, account_id: account, amount_minor: amount });
    await a.accepted([a.event("change", [a.row("location", { id: shopA, branch_id: a.branchId, name: "Shop", version: 1 }), a.row("money_account", { id: cash, branch_id: a.branchId, kind: "cash" }),
      sale(a, 500, "2026-12-30"), sale(a, 700, "2026-12-31"), sale(a, 9, "2026-12-31", "draft"), entry(a, cash, 1200), entry(a, cash, -200), stockRow(a, 8, shopA, soda)])]);
    await b.accepted([b.event("change", [b.row("location", { id: shopB, branch_id: b.branchId, name: "Shop", version: 1 }), b.row("money_account", { id: phone, branch_id: b.branchId, kind: "mobile_money" }),
      sale(b, 40, "2026-12-31"), b.row("sale_return", { id: id(), branch_id: b.branchId, total_minor: 10, business_date: "2026-12-31" }), entry(b, phone, 30), stockRow(b, 3, shopB, soda)])]);
    const { status, body } = await a.call("GET", "/v1/branches?from=2026-12-31&to=2026-12-31");
    assert.equal(status, 200);
    const [main, second] = [body.find((row: any) => row.branchId === a.branchId), body.find((row: any) => row.branchId === b.branchId)];
    assert.deepEqual([body.length, main.sales, main.soldMinor, main.returnedMinor, main.cashMinor, main.bankMinor], [2, 1, 700, 0, 1000, 0]);
    assert.deepEqual([second.sales, second.soldMinor, second.returnedMinor, second.mobileMoneyMinor, second.lastSaleAt], [1, 40, 10, 30, "2026-12-31T09:00:00.000Z"]);
    assert.ok(second.lastSeenAt);
    const stock = (await a.call("GET", `/v1/stock?products=${soda}`)).body;
    assert.deepEqual(stock.map((row: any) => [row.branchId, row.onHand]).sort(), [[a.branchId, 8], [b.branchId, 3]].sort());
    for (const path of ["/v1/branches?from=2026-12-31&to=2026-12-31", `/v1/stock?products=${soda}`]) assert.deepEqual([(await b.call("GET", path)).body.code], ["first_computer_only"]);
    for (const path of ["/v1/branches?from=x&to=2026-12-31", "/v1/stock?products=", "/v1/stock?products=1"]) assert.equal((await a.call("GET", path)).status, 400);
    const other = await new Computer(w).enrol();
    assert.deepEqual((await other.call("GET", `/v1/stock?products=${soda}`)).body, []);
  });
});

describe("access", () => {
  it("answers only signed, timely and unrepeated requests", async () => {
    const a = await new Computer(w).enrol();
    const refused = async (change: Parameters<Computer["call"]>[3]) => { const r = await a.call("GET", "/v1/feed?after=0&limit=1", undefined, change); return [r.status, r.body.code]; };
    assert.deepEqual(await refused({ device: id() }), [401, "not_authenticated"]);
    assert.deepEqual(await refused({ signed: "1".repeat(128) }), [401, "not_authenticated"]);
    const late = await a.call("GET", "/v1/feed?after=0&limit=1", undefined, { time: 1000 });
    assert.equal(late.body.code, "clock");
    assert.ok(Math.abs(late.body.serverTime - Date.now() / 1000) < 5);
    const nonce = id();
    assert.equal((await a.call("GET", "/v1/feed?after=0&limit=1", undefined, { nonce })).status, 200);
    assert.deepEqual(await refused({ nonce }), [401, "repeated"]);
  });

  it("uses a code once, and never opens someone else's business", async () => {
    const a = await new Computer(w).enrol();
    const code = await issue(w, "enrol");
    const thief = new Computer(w, { businessId: a.businessId, owner: a.owner, branchId: id(), deviceId: id(), prefix: "EVIL" });
    const body = (c: Computer, secret: string) => ({ code: secret, businessId: c.businessId, businessName: "X", deviceId: c.deviceId, branchId: c.branchId, numberPrefix: c.prefix, epoch: 1, publicKey: c.publicKey });
    assert.equal((await thief.call("POST", "/v1/enrol", body(thief, code))).body.code, "already_connected");
    const other = new Computer(w);
    assert.equal((await other.call("POST", "/v1/enrol", body(other, code))).status, 200);
    const again = new Computer(w);
    assert.equal((await again.call("POST", "/v1/enrol", body(again, code))).body.code, "invalid_code");
    await w.admin.query("INSERT INTO enrolment_code(code_hash,kind,expires_at) VALUES ($1,'enrol',now()-interval '1 minute')", [sha256Hex("a".repeat(32))]);
    assert.equal((await again.call("POST", "/v1/enrol", body(again, "a".repeat(32)))).body.code, "invalid_code");
  });

  it("keeps businesses apart in the database itself", async () => {
    const [a, b] = [await new Computer(w).enrol(), await new Computer(w).enrol()];
    await a.accepted([a.event("change", [a.row("customer", { id: id(), name: "Private", version: 1 })])]);
    assert.ok(!JSON.stringify(await b.feed()).includes("Private"));
    const client = await w.app.connect();
    try {
      // Without a business nothing is visible, and with one only its own rows.
      for (const table of ["tenant", "device", "event", "entity", "exception", "quarantine", "enrolment_code", "stock"]) assert.equal((await client.query(`SELECT count(*)::int AS n FROM ${table}`)).rows[0].n, 0, table);
      await client.query("BEGIN"); await client.query("SELECT set_config('app.business_id',$1,true)", [b.businessId]);
      assert.equal((await client.query("SELECT count(*)::int AS n FROM entity WHERE business_id=$1", [a.businessId])).rows[0].n, 0);
      await assert.rejects(client.query("INSERT INTO stock VALUES ($1,'l','p',1)", [a.businessId]), /row-level security/);
      await client.query("ROLLBACK");
      for (const sql of ["UPDATE event SET payload='x'", "DELETE FROM event", "DELETE FROM quarantine", "ALTER TABLE event DISABLE ROW LEVEL SECURITY"]) await assert.rejects(client.query(sql), /permission denied|must be owner/, sql);
    } finally { client.release(); }
  });

  it("cuts a computer off at once but keeps what it sends", async () => {
    const a = await new Computer(w).enrol();
    const b = await a.second();
    const staff = b.event("device.revoked", [], { command: { deviceId: a.deviceId }, actor: id() }); b.seq -= 1;
    assert.equal((await b.send([staff]))[0]!.reason, "not_the_owner");
    await a.accepted([a.event("device.revoked", [], { command: { deviceId: b.deviceId } })]);
    const late = await b.call("POST", "/v1/events", { events: [b.event("sale.posted", [stockRow(b, -1)])] });
    assert.deepEqual([late.status, late.body.code], [403, "device_revoked"]);
    assert.equal((await b.call("GET", "/v1/feed?after=0&limit=1")).body.code, "device_revoked");
    assert.ok(await countAside(a) >= 2);
    assert.deepEqual((await a.call("GET", "/v1/devices")).body.map((d: any) => d.status).sort(), ["active", "revoked"]);
  });
});

describe("sharing and conflicts", () => {
  it("shares catalogue changes but never another branch's sales", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const product = a.row("product", { id: id(), sku: "S-1", name: "Soda", version: 1 });
    await a.accepted([a.event("product.created", [product]), a.event("sale.posted", [stockRow(a, 1), a.row("sale", { id: id(), branch_id: a.branchId, status: "posted", total_minor: 5 })])]);
    const seen = await b.feed();
    const tables = seen.events.flatMap((e) => e.payload.rows.map((r: any) => r.t));
    assert.ok(tables.includes("product") && !tables.includes("sale") && !tables.includes("stock_movement"));
    assert.equal((await a.feed()).events.length, 0);
    assert.equal((await b.feed(seen.position)).events.length, 0);
  });

  it("holds the second of two edits until a person chooses", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const rowId = id();
    const at = (c: Computer, name: string, version: number) => c.event("customer.updated", [c.row("customer", { id: rowId, name, version })]);
    await a.accepted([at(a, "Juma", 1)]);
    await a.accepted([at(a, "Juma A", 2)]);
    const [conflict] = await b.exceptions([at(b, "Juma B", 2)]);
    assert.equal(conflict!.kind, "edited_elsewhere");
    assert.equal(conflict!.theirs!["name"], "Juma A");
    // A later edit of the held record joins the same decision.
    await b.accepted([at(b, "Juma B2", 3)]);
    const before = (await a.feed()).position;
    await b.accepted([b.event("sync.resolved", [], { command: { exceptionId: conflict!.id, keep: "mine", note: "B is right" } })]);
    for (const c of [a, b]) {
      const decided = (await c.feed(before)).events.at(-1);
      assert.deepEqual([decided.decided, decided.payload.rows[0].r.name, decided.payload.rows[0].r.version], [true, "Juma B2", 4]);
    }
    // Deciding twice changes nothing.
    await b.accepted([b.event("sync.resolved", [], { command: { exceptionId: conflict!.id, keep: "theirs", note: "again" } })]);
    assert.equal((await a.feed(before)).events.length, 1);
    await a.accepted([at(a, "Juma final", 5)]);
  });

  it("reports taken names, missing stock and passed credit limits without losing the facts", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    await a.accepted([a.event("product.created", [a.row("product", { id: id(), sku: "Oil", version: 1 })])]);
    assert.deepEqual(kinds(await b.exceptions([b.event("product.created", [b.row("product", { id: id(), sku: "OIL ", version: 1 })])])), ["name_taken"]);
    assert.deepEqual(kinds(await b.exceptions([b.event("sale.posted", [stockRow(b, -3, "shop")])])), ["stock_negative"]);
    assert.equal(await stockOf(b, "shop", "soda"), -3);
    const customer = id();
    await a.accepted([a.event("customer.created", [a.row("customer", { id: customer, name: "Neema", version: 1, credit_limit_minor: 100 })])]);
    const sale = (c: Computer, total: number) => c.event("sale.posted", [c.row("sale", { id: id(), branch_id: c.branchId, customer_id: customer, status: "posted", total_minor: total, doc_number: "S" })]);
    await a.accepted([sale(a, 60)]);
    assert.deepEqual(kinds(await b.exceptions([sale(b, 60)])), ["over_credit_limit"]);
  });

  it("invites only for a branch that no computer has kept records for", async () => {
    const a = await new Computer(w).enrol();
    const command = { codeHash: sha256Hex(id()), deviceId: id(), branchId: a.branchId, numberPrefix: "NEW", expiresAt: "2099-01-01T00:00:00Z" };
    assert.deepEqual(kinds(await a.exceptions([a.event("device.invited", [], { command })])), ["invitation_refused"]);
  });

  it("puts simultaneous uploads from two branches in one gapless feed", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const upload = async (c: Computer) => { for (let i = 0; i < 12; i++) await c.accepted([c.event("unit.created", [c.row("unit", { id: id(), name: `${c.prefix}${i}` })])]); };
    await Promise.all([upload(a), upload(b)]);
    let position = 0; const units = new Set<string>();
    for (;;) { const page = (await a.call("GET", `/v1/feed?after=${position}&limit=5`)).body; for (const e of page.events) for (const r of e.payload.rows) if (r.t === "unit") units.add(r.r.name); position = page.position; if (!page.more) break; }
    assert.equal(units.size, 12);
  });
});

describe("people", () => {
  const tomorrow = () => new Date(Date.now() + 86_400_000).toISOString();
  it("says for whom the invitation to a new computer was made", async () => {
    const a = await new Computer(w).enrol();
    const [code, old, manager] = [id(), id(), id()];
    const command = (secret: string, prefix: string) => ({ codeHash: sha256Hex(secret), deviceId: id(), branchId: id(), numberPrefix: prefix, expiresAt: tomorrow() });
    await a.accepted([a.event("device.invited", [], { command: { ...command(code, "ONE"), userId: manager } }), a.event("device.invited", [], { command: command(old, "OLD") })]);
    const join = async (secret: string) => { const c = new Computer(w); return (await c.call("POST", "/v1/join", { code: secret, publicKey: c.publicKey })).body.userId; };
    assert.deepEqual([await join(code), await join(old)], [manager, null]);
  });

  it("lets a person in on the computer of their branch, and nowhere else", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second(); const stranger = await new Computer(w).enrol();
    const [code, person] = [id(), id()];
    const invited = (from: Computer, secret: string, userId: string, actor = from.owner) => from.event("person.invited", [], { actor, command: { codeHash: sha256Hex(secret), branchId: b.branchId, userId, expiresAt: tomorrow() } });
    await a.accepted([a.event("employee.sign_in_added", [a.row("app_user", { id: person, login: "amina", version: 1 })]), invited(a, code, person)]);
    const ask = async (c: Computer, secret = code) => { const { status, body } = await c.call("POST", "/v1/person", { code: secret }); return status === 200 ? body.userId : body.code; };
    assert.deepEqual([await ask(a), await ask(stranger), await ask(b, id())], ["invalid_code", "invalid_code", "invalid_code"]);
    // Again on the same computer, in case the first answer was lost.
    assert.deepEqual([await ask(b), await ask(b)], [person, person]);
    // Nor does it let a new computer in.
    const c = new Computer(w);
    assert.equal((await c.call("POST", "/v1/join", { code, publicKey: c.publicKey })).body.code, "invalid_code");
  });

  it("takes such invitations only from the owner, and only for someone it knows", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const command = { codeHash: sha256Hex(id()), branchId: b.branchId, userId: id(), expiresAt: tomorrow() };
    assert.deepEqual((await a.send([a.event("person.invited", [], { command })])).map((v) => v.reason), ["unknown_person"]);
    assert.deepEqual((await b.send([b.event("person.invited", [], { command, actor: id() })])).map((v) => v.reason), ["not_the_owner"]);
  });

  it("passes on that a role was taken away", async () => {
    const a = await new Computer(w).enrol(); const b = await a.second();
    const gone = id();
    await a.accepted([a.event("employee.sign_in_changed", [a.row("user_role_removal", { id: gone, user_id: id(), removed_at: "2027-01-01T00:00:00Z" })])]);
    assert.ok((await b.feed()).events.some((e) => e.payload.rows.some((r: any) => r.t === "user_role_removal" && r.r.id === gone)));
  });
});

describe("recovery", () => {
  it("gives a restored computer its own events back, a new epoch and a new prefix", async () => {
    const a = await new Computer(w).enrol();
    await a.accepted([a.event("change", [stockRow(a, 5)]), a.event("change", [stockRow(a, 6)])]);
    const lostWithBackup = a.event("change", [stockRow(a, 7)]);
    const code = await issue(w, "replace", a.businessId, a.deviceId);
    const fresh = new Computer(w, { businessId: a.businessId, owner: a.owner, branchId: a.branchId, deviceId: a.deviceId, prefix: "MAIN" });
    const ask = () => fresh.call("POST", "/v1/replace", { code, businessId: fresh.businessId, deviceId: fresh.deviceId, publicKey: fresh.publicKey });
    const got = (await ask()).body;
    assert.deepEqual([got.epoch, got.numberPrefix], [2, "MAINR2"]);
    assert.deepEqual((await ask()).body, got);
    // The old key is worthless from now on.
    assert.equal((await a.call("GET", "/v1/feed?after=0&limit=1")).status, 401);
    const own = (await fresh.call("GET", "/v1/recovery?epoch=1&after=1")).body;
    assert.deepEqual(own.events.map((e: any) => e.seq), [2, 3]);
    // What the backup still held is accepted under its old number; new work waits.
    fresh.seq = 3;
    assert.equal((await fresh.send([fresh.resign(lostWithBackup)]))[0]!.result, "accepted");
    assert.equal((await fresh.send([fresh.event("change", [stockRow(fresh, 1)], {}, { epoch: 2, seq: 1 })]))[0]!.reason, "wrong_epoch");
    assert.equal((await fresh.call("POST", "/v1/recovered", { epoch: 2 })).status, 200);
    fresh.epoch = 2;
    await fresh.accepted([fresh.event("change", [stockRow(fresh, 1)], {}, { seq: 1 })]);
    assert.equal(await stockOf(fresh, "store", "soda"), 19);
  });
});

it("gives codes to whoever may use the SQL editor, and to nobody else", async () => {
  const made = async (sql: string): Promise<string> => (await w.admin.query<{ code: string }>(sql)).rows[0]!.code;
  const outside = !(await w.admin.query("SELECT 1 FROM service_key")).rowCount;
  // The service has its key in a file here, so the database is told its name.
  if (outside) { await assert.rejects(made("SELECT setup_code() AS code"), /Open the address/); await w.admin.query("INSERT INTO service_key(seed,key_id) VALUES ($1,$2)", [Buffer.alloc(32), keyId(w.key.publicKey)]); }
  const [mark, secret, service] = (await made("SELECT setup_code() AS code")).split("-");
  assert.deepEqual([mark, service], ["BM1", keyId(w.key.publicKey)]);
  const a = new Computer(w); a.prefix = `P${id().slice(0, 8).toUpperCase()}`;
  const enrol = { businessId: a.businessId, businessName: "Codes", deviceId: a.deviceId, branchId: a.branchId, numberPrefix: a.prefix, epoch: 1, publicKey: a.publicKey };
  assert.equal((await a.call("POST", "/v1/enrol", { ...enrol, code: secret })).status, 200);
  assert.equal((await a.call("POST", "/v1/enrol", { ...enrol, code: secret })).status, 403);
  assert.equal((await w.admin.query("SELECT business FROM computers WHERE numbers_start_with=$1", [a.prefix])).rows[0].business, "Codes");
  const again = (await made(`SELECT replacement_code('${a.prefix.toLowerCase()}') AS code`)).split("-")[1];
  const fresh = new Computer(w, a);
  assert.equal((await fresh.call("POST", "/v1/replace", { businessId: a.businessId, deviceId: a.deviceId, publicKey: fresh.publicKey, code: again })).body.epoch, 2);
  await assert.rejects(made("SELECT replacement_code('NOBODY') AS code"), /No computer/);
  const client = await w.app.connect();
  try { for (const sql of ["SELECT seed FROM service_key", "SELECT setup_code()", "SELECT * FROM computers"]) await assert.rejects(client.query(sql), /permission denied/, sql); } finally { client.release(); }
});

it("logs nothing about the records", () => { assert.deepEqual(w.logs, []); });

async function scoped<T>(c: Computer, sql: string, values: unknown[]): Promise<T> {
  const client = await w.app.connect();
  try { await client.query("BEGIN"); await client.query("SELECT set_config('app.business_id',$1,true)", [c.businessId]); return (await client.query(sql, values)).rows[0] as T; } finally { await client.query("ROLLBACK"); client.release(); }
}
const stockOf = async (c: Computer, location: string, product: string): Promise<number> => Number((await scoped<{ on_hand: string }>(c, "SELECT on_hand FROM stock WHERE location_id=$1 AND product_id=$2", [location, product])).on_hand);
const countAside = async (c: Computer): Promise<number> => (await scoped<{ n: number }>(c, "SELECT count(*)::int AS n FROM quarantine", [])).n;
