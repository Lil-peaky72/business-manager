// The same service as a Supabase Edge Function. `npm run supabase` makes one file of it.
import { randomBytes } from "node:crypto";
import { Buffer } from "node:buffer";
import pg from "pg";
import { keyId, ServerKey } from "./crypto.ts";
import { answer } from "./service.ts";

declare const Deno: { env: { get(name: string): string | undefined }; serve(handler: (request: Request) => Promise<Response>): unknown };

const pool = new pg.Pool({ connectionString: Deno.env.get("SUPABASE_DB_URL"), max: 2, idleTimeoutMillis: 20_000 });
pool.on("error", (error) => console.error(`database connection lost: ${error.name}`));

/** Made once, the first time that anyone opens the address, and kept in the database. */
let key: Promise<ServerKey> | undefined;
async function loadKey(): Promise<ServerKey> {
  const seed = randomBytes(32);
  await pool.query("INSERT INTO bm_center.service_key(seed,key_id) VALUES ($1,$2) ON CONFLICT DO NOTHING", [seed, keyId(new ServerKey(seed).publicKey)]);
  const { rows } = await pool.query<{ seed: Uint8Array }>("SELECT seed FROM bm_center.service_key");
  return new ServerKey(Buffer.from(rows[0]!.seed));
}

Deno.serve(async (request) => {
  try { await (key ??= loadKey()); } catch (error) {
    key = undefined;
    console.error(`the key could not be read: ${(error as { code?: string }).code ?? "no connection"}`);
    return new Response("The database is not ready. Run the first file in the SQL editor, then open this address again.", { status: 503 });
  }
  const url = new URL(request.url);
  // Supabase puts the name of the function in front. The app signs what comes after it.
  const path = url.pathname.replace(/^\/[^/]+/, "") || "/";
  if (request.method === "GET" && path === "/") return new Response("Business Manager: the central service is ready.");
  const body = Buffer.from(await request.arrayBuffer());
  const made = await answer(pool, await key, { method: request.method, url: path + url.search, header: (name) => request.headers.get(name) ?? "", body }, console.error);
  return new Response(new Uint8Array(made.body), { status: made.status, headers: { "content-type": "application/json", "cache-control": "no-store", "x-bm-signature": made.signature } });
});
