// Made by `npm run supabase` in the folder `server`. Change the source there, not this file.
// Paste all of it into a new Edge Function named "bm", with "Verify JWT" switched off.
import { createHash, createPrivateKey, createPublicKey, randomBytes, sign, verify } from "node:crypto";
import { Buffer } from "node:buffer";
import pg from "npm:pg@8.23.1";

// src/crypto.ts
const PRIVATE_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
const PUBLIC_PREFIX = Buffer.from("302a300506032b6570032100", "hex");
const sha256Hex = (data) => createHash("sha256").update(data).digest("hex");
const keyId = (publicKey) => sha256Hex(publicKey).slice(0, 16);
var ServerKey = class {
	#key;
	publicKey;
	constructor(seed) {
		if (seed.length !== 32) throw new Error("the service key must be 32 bytes");
		this.#key = createPrivateKey({
			key: Buffer.concat([PRIVATE_PREFIX, seed]),
			format: "der",
			type: "pkcs8"
		});
		this.publicKey = createPublicKey(this.#key).export({
			format: "der",
			type: "spki"
		}).subarray(PUBLIC_PREFIX.length);
	}
	sign(text) {
		return sign(null, Buffer.from(text), this.#key).toString("hex");
	}
};
function isSignedBy(publicKey, text, signature) {
	if (publicKey.length !== 32 || !/^[0-9a-f]{128}$/.test(signature)) return false;
	try {
		const key = createPublicKey({
			key: Buffer.concat([PUBLIC_PREFIX, publicKey]),
			format: "der",
			type: "spki"
		});
		return verify(null, Buffer.from(text), key, Buffer.from(signature, "hex"));
	} catch {
		return false;
	}
}
const requestText = (method, path, time, nonce, body) => `BM-REQUEST-1\n${method}\n${path}\n${time}\n${nonce}\n${sha256Hex(body)}`;
const replyText = (nonce, status, body) => `BM-REPLY-1\n${nonce}\n${status}\n${sha256Hex(body)}`;

// src/branches.ts
const minor = (value) => Number(value ?? 0);
async function readBranches(c, businessId, from, to) {
	const { rows } = await c.query(`WITH sold AS (SELECT branch_id, count(*) AS sales, sum((data->>'total_minor')::bigint) AS total, max(data->>'closed_at') AS last_sale FROM entity
                   WHERE business_id=$1 AND table_name='sale' AND data->>'status'='posted' AND data->>'business_date' BETWEEN $2 AND $3 GROUP BY branch_id),
          back AS (SELECT branch_id, sum((data->>'total_minor')::bigint) AS total FROM entity
                   WHERE business_id=$1 AND table_name='sale_return' AND data->>'business_date' BETWEEN $2 AND $3 GROUP BY branch_id),
          money AS (SELECT a.branch_id, a.data->>'kind' AS kind, sum((e.data->>'amount_minor')::bigint) AS total
                    FROM entity e JOIN entity a ON a.business_id=e.business_id AND a.table_name='money_account' AND a.row_id=e.data->>'account_id'
                    WHERE e.business_id=$1 AND e.table_name='cash_entry' GROUP BY 1,2),
          seen AS (SELECT branch_id, max(last_seen_at) AS at FROM device WHERE status<>'revoked' GROUP BY branch_id)
     SELECT b.row_id AS branch_id, sold.sales, sold.total AS sold, sold.last_sale, back.total AS returned, seen.at AS seen,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='cash') AS cash,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='bank') AS bank,
            (SELECT total FROM money m WHERE m.branch_id=b.row_id AND m.kind='mobile_money') AS mobile_money
     FROM entity b LEFT JOIN sold ON sold.branch_id=b.row_id LEFT JOIN back ON back.branch_id=b.row_id LEFT JOIN seen ON seen.branch_id=b.row_id
     WHERE b.business_id=$1 AND b.table_name='branch' ORDER BY lower(b.data->>'name')`, [
		businessId,
		from,
		to
	]);
	return rows.map((row) => ({
		branchId: row["branch_id"],
		sales: Number(row["sales"] ?? 0),
		soldMinor: minor(row["sold"]),
		returnedMinor: minor(row["returned"]),
		cashMinor: minor(row["cash"]),
		bankMinor: minor(row["bank"]),
		mobileMoneyMinor: minor(row["mobile_money"]),
		lastSaleAt: row["last_sale"] ?? null,
		lastSeenAt: row["seen"] ?? null
	}));
}
async function readStock(c, businessId, products) {
	const { rows } = await c.query(`SELECT s.product_id, l.data->>'branch_id' AS branch_id, sum(s.on_hand) AS on_hand
     FROM stock s JOIN entity l ON l.business_id=s.business_id AND l.table_name='location' AND l.row_id=s.location_id
     WHERE s.business_id=$1 AND s.product_id=ANY($2) GROUP BY 1,2`, [businessId, products]);
	return rows.map((row) => ({
		productId: row.product_id,
		branchId: row.branch_id,
		onHand: Number(row.on_hand)
	}));
}

// src/database.ts
const HEAD = "BEGIN; SET LOCAL ROLE bm_app; SET LOCAL search_path = bm_center, pg_temp";
const forBusiness = (businessId) => `SELECT set_config('app.business_id',${pg.escapeLiteral(businessId)},true)`;
async function inTransaction(pool, work, businessId) {
	const client = await pool.connect();
	let broken;
	try {
		await client.query(businessId === void 0 ? HEAD : `${HEAD}; ${forBusiness(businessId)}`);
		const result = await work(client);
		await client.query("COMMIT");
		return result;
	} catch (error) {
		await client.query("ROLLBACK").catch((failure) => {
			broken = failure;
		});
		throw error;
	} finally {
		client.release(broken);
	}
}
const enterBusiness = async (client, businessId) => {
	await client.query(forBusiness(businessId));
};

// src/events.ts
const PAYLOAD_VERSION = 1;
const BUDGET_MS = 2e4;
const SHARED = /* @__PURE__ */ new Set([
	"business",
	"branch",
	"app_user",
	"role",
	"employee",
	"user_role",
	"user_role_removal",
	"unit",
	"category",
	"product",
	"product_unit",
	"price",
	"location",
	"customer",
	"supplier",
	"supplier_contact",
	"expense_category",
	"notice"
]);
const BRANCH = /* @__PURE__ */ new Set([
	"stock_document",
	"stock_document_line",
	"stock_transfer",
	"stock_transfer_line",
	"stock_transfer_receipt",
	"stock_transfer_receipt_line",
	"sale",
	"sale_line",
	"sale_return",
	"sale_return_line",
	"payment",
	"payment_reversal",
	"customer_credit",
	"allocation",
	"customer_opening",
	"customer_opening_reversal",
	"opening_allocation",
	"purchase_order",
	"purchase_order_line",
	"goods_receipt",
	"goods_receipt_line",
	"goods_receipt_reversal",
	"supplier_invoice",
	"supplier_invoice_line",
	"supplier_invoice_reversal",
	"supplier_return",
	"supplier_return_line",
	"supplier_payment",
	"supplier_payment_reversal",
	"supplier_credit",
	"supplier_allocation",
	"money_account",
	"cash_shift",
	"cash_document",
	"cash_count",
	"cash_entry",
	"stock_movement",
	"audit_log"
]);
const lower = (value) => String(value ?? "").trim().toLowerCase();
const NAMES = {
	branch: (r) => String(r["code"]),
	role: (r) => String(r["name"]),
	employee: (r) => String(r["employee_number"]),
	app_user: (r) => lower(r["login"]),
	unit: (r) => lower(r["name"]),
	category: (r) => `${String(r["parent_id"] ?? "")}/${lower(r["name"])}`,
	product: (r) => lower(r["sku"]),
	location: (r) => `${String(r["branch_id"])}/${lower(r["name"])}`,
	expense_category: (r) => lower(r["name"])
};
var Untrusted = class extends Error {};
const newId = () => randomBytes(16).toString("hex");
const canonical = (value) => Array.isArray(value) ? `[${value.map(canonical).join(",")}]` : value !== null && typeof value === "object" ? `{${Object.entries(value).sort(([a], [b]) => a < b ? -1 : 1).map(([k, v]) => `${JSON.stringify(k)}:${canonical(v)}`).join(",")}}` : JSON.stringify(value);
const eventText = (businessId, e) => [
	"BM-EVENT-1",
	businessId,
	e.streamId,
	e.epoch,
	e.seq,
	e.eventId,
	e.type,
	e.schemaVersion,
	e.occurredAt,
	e.payloadHash
].join("\n");
function isWireEvent(value) {
	if (value === null || typeof value !== "object") return false;
	const e = value;
	return [
		"eventId",
		"streamId",
		"type",
		"occurredAt",
		"payload",
		"payloadHash",
		"signature"
	].every((k) => typeof e[k] === "string") && [
		"epoch",
		"seq",
		"schemaVersion"
	].every((k) => Number.isSafeInteger(e[k])) && /^[0-9a-f]{32}$/.test(e["eventId"]);
}
function readPayload(event, businessId) {
	let payload;
	try {
		payload = JSON.parse(event.payload);
	} catch {
		throw new Untrusted("unreadable");
	}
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
const at = (table, id) => `${table}/${id}`;
async function stored(c, businessId, table, id) {
	return (await c.query("SELECT version, writer, data FROM entity WHERE business_id=$1 AND table_name=$2 AND row_id=$3", [
		businessId,
		table,
		id
	])).rows[0];
}
async function store(c, businessId, table, id, data, writer, eventId) {
	await c.query(`INSERT INTO entity(business_id,table_name,row_id,version,branch_id,writer,data,event_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
     ON CONFLICT (business_id,table_name,row_id) DO UPDATE SET version=$4,branch_id=$5,writer=$6,data=$7,event_id=$8`, [
		businessId,
		table,
		id,
		data["version"] ?? null,
		data["branch_id"] ?? null,
		writer,
		JSON.stringify(data),
		eventId
	]);
}
async function open(c, device, event, rows) {
	const x = {
		client: c,
		device,
		event,
		exceptions: [],
		shared: [],
		known: /* @__PURE__ */ new Map(),
		changed: /* @__PURE__ */ new Map(),
		waiting: /* @__PURE__ */ new Set(),
		joined: /* @__PURE__ */ new Map(),
		raised: [],
		holders: /* @__PURE__ */ new Map(),
		names: /* @__PURE__ */ new Map(),
		renamed: /* @__PURE__ */ new Map(),
		moved: /* @__PURE__ */ new Map()
	};
	const own = rows.filter((row) => row.t !== "role_permission");
	if (!own.length) return x;
	const [tables, ids] = [own.map((row) => row.t), own.map((row) => String(row.r["id"]))];
	const known = await c.query("SELECT table_name,row_id,version,writer,data FROM entity WHERE business_id=$1 AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))", [
		device.businessId,
		tables,
		ids
	]);
	for (const row of known.rows) x.known.set(at(row.table_name, row.row_id), row);
	if (!own.some((row) => SHARED.has(row.t))) return x;
	const names = own.map((row) => NAMES[row.t]?.(row.r) ?? "");
	const more = await c.query(`SELECT false AS held,table_name,row_id,name FROM entity_name WHERE business_id=$1 AND ((table_name,name) IN (SELECT * FROM unnest($2::text[],$4::text[])) OR (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[])))
     UNION ALL SELECT true,table_name,row_id,'' FROM exception WHERE business_id=$1 AND state='open' AND mine IS NOT NULL AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))`, [
		device.businessId,
		tables,
		ids,
		names
	]);
	for (const row of more.rows) if (row.held) x.waiting.add(at(row.table_name, row.row_id));
	else {
		x.holders.set(at(row.table_name, row.name), row.row_id);
		x.names.set(at(row.table_name, row.row_id), row.name);
	}
	return x;
}
async function close(x) {
	const { client: c, device: { businessId }, event } = x;
	if (x.changed.size) {
		const rows = [...x.changed.values()];
		await c.query(`INSERT INTO entity(business_id,table_name,row_id,version,branch_id,writer,data,event_id)
       SELECT $1,t,i,v,b,$6,d::jsonb,$7 FROM unnest($2::text[],$3::text[],$4::bigint[],$5::text[],$8::text[]) AS n(t,i,v,b,d)
       ON CONFLICT (business_id,table_name,row_id) DO UPDATE SET version=excluded.version,branch_id=excluded.branch_id,writer=excluded.writer,data=excluded.data,event_id=excluded.event_id`, [
			businessId,
			rows.map((r) => r.table),
			rows.map((r) => r.id),
			rows.map((r) => r.data["version"] ?? null),
			rows.map((r) => r.data["branch_id"] ?? null),
			event.streamId,
			event.eventId,
			rows.map((r) => JSON.stringify(r.data))
		]);
	}
	if (x.renamed.size) {
		const rows = [...x.renamed.values()];
		await c.query("DELETE FROM entity_name WHERE business_id=$1 AND (table_name,row_id) IN (SELECT * FROM unnest($2::text[],$3::text[]))", [
			businessId,
			rows.map((r) => r.table),
			rows.map((r) => r.id)
		]);
		await c.query("INSERT INTO entity_name(business_id,table_name,name,row_id) SELECT $1,* FROM unnest($2::text[],$3::text[],$4::text[])", [
			businessId,
			rows.map((r) => r.table),
			rows.map((r) => r.name),
			rows.map((r) => r.id)
		]);
	}
	if (x.moved.size) {
		const rows = [...x.moved.values()];
		const { rows: now } = await c.query(`INSERT INTO stock(business_id,location_id,product_id,on_hand) SELECT $1,* FROM unnest($2::text[],$3::text[],$4::bigint[])
       ON CONFLICT (business_id,location_id,product_id) DO UPDATE SET on_hand=stock.on_hand+excluded.on_hand RETURNING location_id,product_id,on_hand`, [
			businessId,
			rows.map((r) => r.location),
			rows.map((r) => r.product),
			rows.map((r) => String(r.quantity))
		]);
		for (const row of now) if (Number(row.on_hand) < 0) raise(x, {
			kind: "stock_negative",
			locationId: row.location_id,
			productId: row.product_id,
			onHand: row.on_hand
		});
	}
	for (const held of x.joined.values()) await c.query("UPDATE exception SET mine=$4 WHERE business_id=$1 AND table_name=$2 AND row_id=$3 AND state='open' AND mine IS NOT NULL", [
		businessId,
		held.table,
		held.rowId,
		JSON.stringify(held.mine)
	]);
}
async function writeRaised(x) {
	for (const { exception, held } of x.raised.splice(0)) await x.client.query("INSERT INTO exception(id,business_id,event_id,stream_id,kind,table_name,row_id,mine,detail) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)", [
		exception.id,
		x.device.businessId,
		x.event.eventId,
		x.event.streamId,
		exception.kind,
		held?.table ?? null,
		held?.rowId ?? null,
		held ? JSON.stringify(held.mine) : null,
		JSON.stringify(exception)
	]);
}
function claimName(x, table, id, data) {
	const nameOf = NAMES[table];
	if (!nameOf) return true;
	const name = nameOf(data);
	const holder = x.holders.get(at(table, name));
	if (holder === id) return true;
	if (holder !== void 0) return false;
	const before = x.names.get(at(table, id));
	if (before !== void 0) x.holders.delete(at(table, before));
	x.holders.set(at(table, name), id);
	x.names.set(at(table, id), name);
	x.renamed.set(at(table, id), {
		table,
		id,
		name
	});
	return true;
}
function raise(x, exception, held) {
	const full = {
		...exception,
		id: newId(),
		kind: String(exception["kind"])
	};
	x.raised.push({
		exception: full,
		held
	});
	if (held) x.waiting.add(at(held.table, held.rowId));
	x.exceptions.push(full);
}
function applyShared(x, row) {
	const { event } = x;
	const id = String(row.r["id"]);
	const current = x.known.get(at(row.t, id));
	if (current && canonical(current.data) === canonical(row.r)) return;
	if (x.waiting.has(at(row.t, id))) {
		const mine = {
			table: row.t,
			rowId: id,
			mine: row.r
		};
		const raised = x.raised.find(({ held }) => held?.table === row.t && held.rowId === id);
		if (raised) raised.held = mine;
		else x.joined.set(at(row.t, id), mine);
		return;
	}
	if (current) {
		const version = Number(row.r["version"]);
		if (!(current.version !== null ? version > Number(current.version) && (current.writer === event.streamId || version === Number(current.version) + 1) : current.writer === event.streamId)) return raise(x, {
			kind: "edited_elsewhere",
			table: row.t,
			rowId: id,
			mine: row.r,
			theirs: current.data
		}, {
			table: row.t,
			rowId: id,
			mine: row.r
		});
	}
	if (!claimName(x, row.t, id, row.r)) return raise(x, {
		kind: "name_taken",
		table: row.t,
		rowId: id,
		mine: row.r
	}, {
		table: row.t,
		rowId: id,
		mine: row.r
	});
	change(x, row.t, id, row.r);
	x.shared.push(row);
}
function change(x, table, id, data) {
	x.changed.set(at(table, id), {
		table,
		id,
		data
	});
	x.known.set(at(table, id), {
		version: data["version"] === void 0 || data["version"] === null ? null : String(data["version"]),
		writer: x.event.streamId,
		data
	});
}
async function applyFact(x, row) {
	const { client: c, device, event } = x;
	const id = String(row.r["id"]);
	const branch = row.r["branch_id"];
	if (typeof branch === "string" && branch !== device.branchId && row.t !== "audit_log") {
		if (event.type !== "baseline") throw new Untrusted("another_branch");
		if ((await c.query("SELECT 1 FROM device WHERE business_id=$1 AND branch_id=$2 AND device_id<>$3", [
			device.businessId,
			branch,
			device.deviceId
		])).rowCount) throw new Untrusted("another_branch");
	}
	const current = x.known.get(at(row.t, id));
	if (current && current.writer !== event.streamId) throw new Untrusted("another_branch");
	change(x, row.t, id, row.r);
	if (row.t === "stock_movement" && !current) {
		const [location, product] = [String(row.r["location_id"]), String(row.r["product_id"])];
		const moved = x.moved.get(`${location}/${product}`) ?? {
			location,
			product,
			quantity: 0n
		};
		if (!Number.isSafeInteger(row.r["qty_base"])) throw new Untrusted("unreadable");
		moved.quantity += BigInt(row.r["qty_base"]);
		x.moved.set(`${location}/${product}`, moved);
	}
}
async function checkCredit(x, sale) {
	const customer = sale["customer_id"];
	if (typeof customer !== "string") return;
	const { rows } = await x.client.query(`WITH sales AS (SELECT row_id, (data->>'total_minor')::bigint AS total FROM entity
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
	if (found?.credit_limit != null && BigInt(found.owed) > BigInt(found.credit_limit)) raise(x, {
		kind: "over_credit_limit",
		customerId: customer,
		saleNumber: sale["doc_number"],
		owedMinor: found.owed,
		limitMinor: found.credit_limit
	});
}
async function runCommand(x, command, actor) {
	const { client: c, device: { businessId, deviceId }, event } = x;
	const owner = (await stored(c, businessId, "business", businessId))?.data["owner_user_id"];
	const text = (key) => {
		const value = command[key];
		if (typeof value !== "string" || !value) throw new Untrusted("unreadable");
		return value;
	};
	if (event.type === "device.invited" || event.type === "device.revoked" || event.type === "person.invited") {
		if (!owner || actor !== owner) throw new Untrusted("not_the_owner");
	}
	if (event.type === "device.invited") {
		const branch = text("branchId");
		const taken = await c.query("SELECT 1 FROM device WHERE business_id=$1 AND ((branch_id=$2 AND status<>'revoked') OR number_prefix=$3)", [
			businessId,
			branch,
			text("numberPrefix")
		]);
		const history = await c.query("SELECT 1 FROM entity WHERE business_id=$1 AND branch_id=$2 AND table_name IN ('stock_movement','cash_entry','sale') LIMIT 1", [businessId, branch]);
		if (taken.rowCount || history.rowCount) return raise(x, {
			kind: "invitation_refused",
			branchId: branch,
			why: taken.rowCount ? "branch_or_prefix_in_use" : "branch_has_records"
		});
		await c.query(`INSERT INTO enrolment_code(code_hash,kind,business_id,device_id,branch_id,number_prefix,expires_at,user_id) VALUES ($1,'join',$2,$3,$4,$5,LEAST($6::timestamptz, now()+interval '2 days'),$7)`, [
			text("codeHash"),
			businessId,
			text("deviceId"),
			branch,
			text("numberPrefix"),
			text("expiresAt"),
			typeof command["userId"] === "string" ? command["userId"] : null
		]);
	} else if (event.type === "person.invited") {
		const [branch, person] = [text("branchId"), text("userId")];
		if (!await stored(c, businessId, "app_user", person)) throw new Untrusted("unknown_person");
		await c.query(`INSERT INTO enrolment_code(code_hash,kind,business_id,branch_id,expires_at,user_id) VALUES ($1,'person',$2,$3,LEAST($4::timestamptz, now()+interval '2 days'),$5)`, [
			text("codeHash"),
			businessId,
			branch,
			text("expiresAt"),
			person
		]);
	} else if (event.type === "device.revoked") {
		if (text("deviceId") === deviceId) throw new Untrusted("unreadable");
		await c.query("UPDATE device SET status='revoked',revoked_at=now() WHERE business_id=$1 AND device_id=$2", [businessId, text("deviceId")]);
	} else if (event.type === "sync.resolved") await decide(x, text("exceptionId"), text("keep"), command);
	else throw new Untrusted("unknown_command");
}
async function claimNameNow(c, businessId, table, id, data) {
	const nameOf = NAMES[table];
	if (!nameOf) return true;
	const name = nameOf(data);
	const holder = (await c.query("SELECT row_id FROM entity_name WHERE business_id=$1 AND table_name=$2 AND name=$3", [
		businessId,
		table,
		name
	])).rows[0];
	if (holder && holder.row_id !== id) return false;
	await c.query("DELETE FROM entity_name WHERE business_id=$1 AND table_name=$2 AND row_id=$3", [
		businessId,
		table,
		id
	]);
	await c.query("INSERT INTO entity_name(business_id,table_name,name,row_id) VALUES ($1,$2,$3,$4)", [
		businessId,
		table,
		name,
		id
	]);
	return true;
}
async function decide(x, id, keep, command) {
	const { client: c, device: { businessId } } = x;
	const { rows } = await c.query("UPDATE exception SET state='resolved',resolved_at=now(),resolution=$3 WHERE business_id=$1 AND id=$2 AND state='open' RETURNING kind,table_name,row_id,mine", [
		businessId,
		id,
		JSON.stringify(command)
	]);
	const found = rows[0];
	if (!found?.table_name || !found.row_id || !found.mine) return;
	const current = await stored(c, businessId, found.table_name, found.row_id);
	const chosen = keep === "mine" ? found.mine : current?.data;
	if (!chosen) return;
	const version = found.mine["version"] === void 0 ? {} : { version: Math.max(Number(found.mine["version"]), Number(current?.version ?? 0)) + 1 };
	const decided = {
		...chosen,
		...version
	};
	if (!await claimNameNow(c, businessId, found.table_name, found.row_id, decided)) return raise(x, {
		kind: "name_taken",
		table: found.table_name,
		rowId: found.row_id,
		mine: found.mine
	}, {
		table: found.table_name,
		rowId: found.row_id,
		mine: found.mine
	});
	const writer = keep === "mine" ? x.event.streamId : current?.writer ?? x.event.streamId;
	const eventId = newId();
	await store(c, businessId, found.table_name, found.row_id, decided, writer, eventId);
	const position = await nextPosition(c, businessId);
	const payload = JSON.stringify(found.table_name === "role_permission" ? {
		rows: [],
		sets: { role_permission: decided["set"] }
	} : { rows: [{
		t: found.table_name,
		r: decided
	}] });
	await c.query(`INSERT INTO event(business_id,event_id,position,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature,shared,decided)
     VALUES ($1,$2,$3,'service',1,$4,'sync.decided',$5,$6,$7,$8,'',$9,true)`, [
		businessId,
		eventId,
		position,
		position,
		PAYLOAD_VERSION,
		(/* @__PURE__ */ new Date()).toISOString(),
		payload,
		sha256Hex(payload),
		payload
	]);
}
const nextPosition = async (c, businessId) => (await c.query("UPDATE tenant SET position=position+1 WHERE business_id=$1 RETURNING position", [businessId])).rows[0].position;
async function setAside(c, device, event, reason) {
	const body = JSON.stringify(event);
	await c.query("INSERT INTO quarantine(business_id,device_id,event_id,reason,body,body_hash) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING", [
		device.businessId,
		device.deviceId,
		String(event.eventId ?? ""),
		reason,
		body,
		sha256Hex(body)
	]);
	return {
		eventId: String(event.eventId ?? ""),
		result: "quarantined",
		reason
	};
}
async function acceptEvents(c, device, events, budget = BUDGET_MS) {
	const started = Date.now();
	await c.query("SELECT 1 FROM tenant WHERE business_id=$1 FOR UPDATE", [device.businessId]);
	const wired = events.filter(isWireEvent);
	const placeOf = (e) => `${e.streamId}/${e.epoch}/${e.seq}`;
	const before = wired.length ? (await c.query("SELECT event_id,payload_hash,stream_id,epoch,seq FROM event WHERE business_id=$1 AND (event_id=ANY($2) OR (stream_id=$3 AND (epoch,seq) IN (SELECT * FROM unnest($4::bigint[],$5::bigint[]))))", [
		device.businessId,
		wired.map((e) => e.eventId),
		device.deviceId,
		wired.map((e) => e.epoch),
		wired.map((e) => e.seq)
	])).rows.map((e) => ({
		event_id: e.event_id,
		payload_hash: e.payload_hash,
		place: `${e.stream_id}/${e.epoch}/${e.seq}`
	})) : [];
	const verdicts = [];
	let expected;
	for (const candidate of events) {
		if (verdicts.length && Date.now() - started > budget) break;
		if (!isWireEvent(candidate)) {
			verdicts.push(await setAside(c, device, candidate ?? {}, "unreadable"));
			continue;
		}
		const event = candidate;
		const bad = event.streamId !== device.deviceId ? "wrong_stream" : event.schemaVersion !== PAYLOAD_VERSION ? "unknown_version" : sha256Hex(event.payload) !== event.payloadHash ? "altered" : !isSignedBy(device.publicKey, eventText(device.businessId, event), event.signature) ? "bad_signature" : void 0;
		if (bad) {
			verdicts.push(await setAside(c, device, event, bad));
			continue;
		}
		if (device.status === "revoked") {
			verdicts.push(await setAside(c, device, event, "device_revoked"));
			continue;
		}
		const known = before.filter((e) => e.event_id === event.eventId || e.place === placeOf(event));
		if (known.length) {
			const same = known.length === 1 && known[0].event_id === event.eventId && known[0].payload_hash === event.payloadHash;
			verdicts.push(same ? {
				eventId: event.eventId,
				result: "duplicate"
			} : await setAside(c, device, event, "altered"));
			continue;
		}
		if (event.epoch !== (device.status === "recovering" ? device.epoch - 1 : device.epoch)) {
			verdicts.push(await setAside(c, device, event, "wrong_epoch"));
			continue;
		}
		expected ??= Number((await c.query("SELECT COALESCE(max(seq),0)+1 AS next FROM event WHERE business_id=$1 AND stream_id=$2 AND epoch=$3", [
			device.businessId,
			event.streamId,
			event.epoch
		])).rows[0].next);
		if (event.seq !== expected) {
			verdicts.push({
				eventId: event.eventId,
				result: "waiting",
				expectedSeq: expected
			});
			continue;
		}
		let x;
		let saved = false;
		try {
			const payload = readPayload(event, device.businessId);
			x = await open(c, device, event, payload.rows);
			for (const row of payload.rows) {
				if (row.t === "role_permission") continue;
				if (SHARED.has(row.t)) applyShared(x, row);
				else await applyFact(x, row);
			}
			if (payload.command) {
				await c.query("SAVEPOINT one_event");
				saved = true;
			}
			await close(x);
			for (const row of payload.rows) if (row.t === "sale" && row.r["status"] === "posted" && event.type !== "baseline") await checkCredit(x, row.r);
			const permissions = payload.sets?.role_permission ?? (payload.rows.some((row) => row.t === "role_permission") ? payload.rows.filter((row) => row.t === "role_permission").map((row) => row.r) : void 0);
			if (permissions) {
				const row = {
					id: "all",
					business_id: device.businessId,
					set: permissions
				};
				const current = await stored(c, device.businessId, "role_permission", "all");
				if ((await c.query("UPDATE exception SET mine=$2 WHERE business_id=$1 AND table_name='role_permission' AND state='open' AND mine IS NOT NULL", [device.businessId, JSON.stringify(row)])).rowCount) {} else if (current && current.writer !== event.streamId) raise(x, {
					kind: "edited_elsewhere",
					table: "role_permission",
					rowId: "all"
				}, {
					table: "role_permission",
					rowId: "all",
					mine: row
				});
				else {
					await store(c, device.businessId, "role_permission", "all", row, event.streamId, event.eventId);
					x.sets = { role_permission: permissions };
				}
			}
			if (payload.command) await runCommand(x, payload.command, payload.actor);
		} catch (error) {
			if (!(error instanceof Untrusted)) throw error;
			if (saved) await c.query("ROLLBACK TO SAVEPOINT one_event");
			verdicts.push(await setAside(c, device, event, error.message));
			continue;
		}
		await writeRaised(x);
		const shared = x.shared.length || x.sets ? JSON.stringify({
			rows: x.shared,
			...x.sets ? { sets: x.sets } : {}
		}) : null;
		await c.query(`WITH next AS (UPDATE tenant SET position=position+1 WHERE business_id=$1 RETURNING position)
       INSERT INTO event(business_id,event_id,position,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature,shared)
       SELECT $1,$2,next.position,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::jsonb FROM next`, [
			device.businessId,
			event.eventId,
			event.streamId,
			event.epoch,
			event.seq,
			event.type,
			event.schemaVersion,
			event.occurredAt,
			event.payload,
			event.payloadHash,
			event.signature,
			shared
		]);
		before.push({
			event_id: event.eventId,
			payload_hash: event.payloadHash,
			place: placeOf(event)
		});
		expected += 1;
		verdicts.push(x.exceptions.length ? {
			eventId: event.eventId,
			result: "accepted_with_exception",
			exceptions: x.exceptions
		} : {
			eventId: event.eventId,
			result: "accepted"
		});
	}
	return verdicts;
}
async function readFeed(c, device, after, limit) {
	const top = Number((await c.query("SELECT position FROM tenant WHERE business_id=$1", [device.businessId])).rows[0].position);
	const { rows } = await c.query(`SELECT position,event_id,stream_id,epoch,seq,shared,decided FROM event
     WHERE business_id=$1 AND position>$2 AND position<=$3 AND shared IS NOT NULL AND (stream_id<>$4 OR decided) ORDER BY position LIMIT $5`, [
		device.businessId,
		after,
		top,
		device.deviceId,
		limit + 1
	]);
	const more = rows.length > limit;
	const page = rows.slice(0, limit);
	return {
		events: page.map((e) => ({
			position: Number(e.position),
			eventId: e.event_id,
			streamId: e.stream_id,
			epoch: Number(e.epoch),
			seq: Number(e.seq),
			decided: e.decided,
			payload: e.shared
		})),
		position: more ? Number(page.at(-1).position) : Math.max(top, after),
		more
	};
}
async function readOwn(c, device, epoch, after) {
	const { rows } = await c.query("SELECT event_id,stream_id,epoch,seq,type,schema_version,occurred_at,payload,payload_hash,signature FROM event WHERE business_id=$1 AND stream_id=$2 AND epoch=$3 AND seq>$4 ORDER BY seq LIMIT 101", [
		device.businessId,
		device.deviceId,
		epoch,
		after
	]);
	return {
		events: rows.slice(0, 100).map((e) => ({
			eventId: e["event_id"],
			streamId: e["stream_id"],
			epoch: Number(e["epoch"]),
			seq: Number(e["seq"]),
			type: e["type"],
			schemaVersion: Number(e["schema_version"]),
			occurredAt: e["occurred_at"],
			payload: e["payload"],
			payloadHash: e["payload_hash"],
			signature: e["signature"]
		})),
		more: rows.length > 100
	};
}

// src/service.ts
const MAX_BODY = 8388608;
const MAX_EVENTS = 100;
const CLOCK_SECONDS = 300;
var Refusal = class extends Error {
	status;
	code;
	extra;
	constructor(status, code, message, extra = {}) {
		super(message);
		this.status = status;
		this.code = code;
		this.extra = extra;
	}
};
const refuse = (status, code, message, extra) => {
	throw new Refusal(status, code, message, extra);
};
const parse = (body) => {
	try {
		const value = JSON.parse(body.toString("utf8"));
		if (value !== null && typeof value === "object") return value;
	} catch {}
	return refuse(400, "unreadable", "The request could not be read.");
};
const field = (body, name, pattern = /^.{1,200}$/) => {
	const value = body[name];
	return typeof value === "string" && pattern.test(value) ? value : refuse(400, "unreadable", `${name} is missing or not valid.`);
};
const number = (value) => {
	const n = Number(value);
	return Number.isSafeInteger(n) && n >= 0 ? n : refuse(400, "unreadable", "A number is not valid.");
};
const HEX32 = /^[0-9a-f]{32}$/;
const KEY = /^[0-9a-f]{64}$/;
function checkSignature(request, publicKey) {
	const [time, nonce] = [request.header("x-bm-time"), request.header("x-bm-nonce")];
	if (!/^[0-9a-f]{32}$/.test(nonce) || !isSignedBy(publicKey, requestText(request.method, request.url, time, nonce, request.body), request.header("x-bm-signature"))) refuse(401, "not_authenticated", "This computer could not be recognised.");
	const now = Math.floor(Date.now() / 1e3);
	if (!(Math.abs(Number(time) - now) <= CLOCK_SECONDS)) refuse(401, "clock", "This computer's clock is wrong.", { serverTime: now });
}
async function authenticate(pool, request) {
	const deviceId = request.header("x-bm-device");
	return inTransaction(pool, async (c) => {
		const { rows } = await c.query("SELECT * FROM find_device($1)", [deviceId]);
		const row = rows[0] ?? refuse(401, "not_authenticated", "This computer could not be recognised.");
		checkSignature(request, row.public_key);
		if (!(await c.query("WITH old AS (DELETE FROM request_nonce WHERE seen_at < now() - interval '20 minutes') INSERT INTO request_nonce(device_id,nonce) VALUES ($1,$2) ON CONFLICT DO NOTHING", [deviceId, request.header("x-bm-nonce")])).rowCount) refuse(401, "repeated", "This request was already used.");
		return {
			businessId: row.business_id,
			deviceId,
			branchId: row.branch_id,
			publicKey: row.public_key,
			numberPrefix: row.number_prefix,
			epoch: Number(row.epoch),
			status: row.status
		};
	});
}
const enrolled = (d) => ({
	businessId: d.businessId,
	deviceId: d.deviceId,
	branchId: d.branchId,
	numberPrefix: d.numberPrefix,
	epoch: d.epoch
});
const badCode = () => refuse(403, "invalid_code", "That code is wrong, was already used or has expired.");
const redeem = async (c, code, kind) => (await c.query("SELECT * FROM redeem_code($1,$2)", [sha256Hex(code), kind])).rows[0];
async function enrol(pool, body) {
	const businessId = field(body, "businessId", HEX32);
	const device = {
		businessId,
		deviceId: field(body, "deviceId", HEX32),
		branchId: field(body, "branchId", HEX32),
		numberPrefix: field(body, "numberPrefix", /^[A-Z0-9]{1,24}$/),
		epoch: number(String(body["epoch"]))
	};
	return inTransaction(pool, async (c) => {
		if (!await redeem(c, field(body, "code", HEX32), "enrol")) badCode();
		if (!(await c.query("INSERT INTO tenant(business_id,name) VALUES ($1,$2) ON CONFLICT DO NOTHING", [businessId, field(body, "businessName", /^.{1,160}$/)])).rowCount) refuse(409, "already_connected", "This business is already connected. Ask for a replacement code instead.");
		await c.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,$6,'active')", [
			device.deviceId,
			businessId,
			device.branchId,
			Buffer.from(field(body, "publicKey", KEY), "hex"),
			device.numberPrefix,
			device.epoch
		]);
		return enrolled(device);
	}, businessId);
}
async function join(pool, body) {
	return inTransaction(pool, async (c) => {
		const code = await redeem(c, field(body, "code", HEX32), "join") ?? badCode();
		await enterBusiness(c, code.business_id);
		await c.query("INSERT INTO device(device_id,business_id,branch_id,public_key,number_prefix,epoch,status) VALUES ($1,$2,$3,$4,$5,1,'active')", [
			code.device_id,
			code.business_id,
			code.branch_id,
			Buffer.from(field(body, "publicKey", KEY), "hex"),
			code.number_prefix
		]);
		return {
			...enrolled({
				businessId: code.business_id,
				deviceId: code.device_id,
				branchId: code.branch_id,
				numberPrefix: code.number_prefix,
				epoch: 1
			}),
			userId: code.user_id
		};
	});
}
async function replace(pool, body) {
	const [businessId, deviceId] = [field(body, "businessId", HEX32), field(body, "deviceId", HEX32)];
	const publicKey = Buffer.from(field(body, "publicKey", KEY), "hex");
	return inTransaction(pool, async (c) => {
		const current = (await c.query("SELECT branch_id,public_key,number_prefix,epoch,status FROM device WHERE device_id=$1 FOR UPDATE", [deviceId])).rows[0] ?? badCode();
		if (current.status === "recovering" && current.public_key.equals(publicKey)) return enrolled({
			businessId,
			deviceId,
			branchId: current.branch_id,
			numberPrefix: current.number_prefix,
			epoch: Number(current.epoch)
		});
		const code = await redeem(c, field(body, "code", HEX32), "replace");
		if (!code || code.business_id !== businessId || code.device_id !== deviceId) badCode();
		if (current.status === "revoked") refuse(403, "device_revoked", "This computer was disconnected from the business.");
		const epoch = Number(current.epoch) + 1;
		const numberPrefix = `${current.number_prefix.replace(/R\d+$/, "")}R${epoch}`;
		await c.query("UPDATE device SET public_key=$2,epoch=$3,number_prefix=$4,status='recovering' WHERE device_id=$1", [
			deviceId,
			publicKey,
			epoch,
			numberPrefix
		]);
		return enrolled({
			businessId,
			deviceId,
			branchId: current.branch_id,
			numberPrefix,
			epoch
		});
	}, businessId);
}
async function route(pool, key, request, budget) {
	const url = new URL(request.url, "http://service");
	const path = `${request.method} ${url.pathname}`;
	if (path === "GET /health") return inTransaction(pool, async () => ({ ok: true }));
	if (path === "GET /v1/key") return { publicKey: key.publicKey.toString("hex") };
	if (path === "POST /v1/enrol" || path === "POST /v1/join" || path === "POST /v1/replace") {
		const json = parse(request.body);
		checkSignature(request, Buffer.from(field(json, "publicKey", KEY), "hex"));
		return path.endsWith("enrol") ? enrol(pool, json) : path.endsWith("join") ? join(pool, json) : replace(pool, json);
	}
	const device = await authenticate(pool, request);
	if (path === "POST /v1/events") {
		const events = parse(request.body)["events"];
		if (!Array.isArray(events) || events.length > MAX_EVENTS) return refuse(400, "unreadable", "Send up to 100 events at a time.");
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
				const { rows } = await c.query("SELECT accept_person($1,$2,$3,$4) AS user_id", [
					sha256Hex(field(parse(request.body), "code", HEX32)),
					device.businessId,
					device.branchId,
					device.deviceId
				]);
				return { userId: rows[0]?.user_id ?? badCode() };
			}
			case "POST /v1/recovered":
				if (parse(request.body)["epoch"] !== device.epoch) refuse(409, "wrong_epoch", "Start the recovery again.");
				await c.query("UPDATE device SET status='active' WHERE device_id=$1 AND status='recovering'", [device.deviceId]);
				return { ok: true };
			case "GET /v1/devices": return (await c.query("SELECT device_id,branch_id,number_prefix,status,enrolled_at,last_seen_at FROM device ORDER BY enrolled_at")).rows.map((d) => ({
				deviceId: d["device_id"],
				branchId: d["branch_id"],
				numberPrefix: d["number_prefix"],
				status: d["status"],
				enrolledAt: d["enrolled_at"],
				lastSeenAt: d["last_seen_at"]
			}));
			case "GET /v1/branches":
			case "GET /v1/stock": {
				if ((await c.query("SELECT device_id FROM device ORDER BY enrolled_at, device_id LIMIT 1")).rows[0]?.device_id !== device.deviceId) refuse(403, "first_computer_only", "All branches are shown only on the first computer of the business.");
				const day = (name) => {
					const value = url.searchParams.get(name) ?? "";
					return /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : refuse(400, "unreadable", "A date is not valid.");
				};
				if (path === "GET /v1/branches") return readBranches(c, device.businessId, day("from"), day("to"));
				const products = (url.searchParams.get("products") ?? "").split(",");
				return products.length <= 100 && products.every((id) => HEX32.test(id)) ? readStock(c, device.businessId, products) : refuse(400, "unreadable", "The products are not valid.");
			}
			default: return refuse(404, "not_found", "There is nothing at this address.");
		}
	}, device.businessId);
}
async function answer(pool, key, request, log, budget) {
	let [status, value] = [200, void 0];
	try {
		if (request.body.length > 8388608) refuse(413, "too_large", "The request is too large.");
		value = await route(pool, key, request, budget);
	} catch (error) {
		if (error instanceof Refusal) [status, value] = [error.status, {
			code: error.code,
			message: error.message,
			...error.extra
		}];
		else {
			log(`${request.method} ${request.url.split("?")[0]}: ${error instanceof Error ? `${error.name} ${error.code ?? ""}` : "failure"}`);
			[status, value] = [503, {
				code: "unavailable",
				message: "The service had a problem. Nothing was lost; try again."
			}];
		}
	}
	const body = Buffer.from(JSON.stringify(value));
	return {
		status,
		body,
		signature: key.sign(replyText(request.header("x-bm-nonce"), status, body))
	};
}

// src/edge.ts
const pool = new pg.Pool({
	connectionString: Deno.env.get("SUPABASE_DB_URL"),
	max: 2,
	idleTimeoutMillis: 2e4
});
pool.on("error", (error) => console.error(`database connection lost: ${error.name}`));
let key;
async function loadKey() {
	const seed = randomBytes(32);
	await pool.query("INSERT INTO bm_center.service_key(seed,key_id) VALUES ($1,$2) ON CONFLICT DO NOTHING", [seed, keyId(new ServerKey(seed).publicKey)]);
	const { rows } = await pool.query("SELECT seed FROM bm_center.service_key");
	return new ServerKey(Buffer.from(rows[0].seed));
}
Deno.serve(async (request) => {
	try {
		await (key ??= loadKey());
	} catch (error) {
		key = void 0;
		console.error(`the key could not be read: ${error.code ?? "no connection"}`);
		return new Response("The database is not ready. Run the first file in the SQL editor, then open this address again.", { status: 503 });
	}
	const url = new URL(request.url);
	const path = url.pathname.replace(/^\/[^/]+/, "") || "/";
	if (request.method === "GET" && path === "/") return new Response("Business Manager: the central service is ready.");
	const body = Buffer.from(await request.arrayBuffer());
	const made = await answer(pool, await key, {
		method: request.method,
		url: path + url.search,
		header: (name) => request.headers.get(name) ?? "",
		body
	}, console.error);
	return new Response(new Uint8Array(made.body), {
		status: made.status,
		headers: {
			"content-type": "application/json",
			"cache-control": "no-store",
			"x-bm-signature": made.signature
		}
	});
});

export {  };