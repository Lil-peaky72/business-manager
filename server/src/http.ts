// Carries requests over plain HTTP on this machine. A proxy in front ends TLS.
import { Buffer } from "node:buffer";
import { createServer, type Server } from "node:http";
import type { Pool } from "pg";
import type { ServerKey } from "./crypto.ts";
import { answer, MAX_BODY } from "./service.ts";

export function createService(pool: Pool, key: ServerKey, log: (line: string) => void = console.error, budget?: number): Server {
  const server = createServer((request, response) => {
    void (async () => {
      const chunks: Buffer[] = [];
      let size = 0;
      // One byte too many is enough to refuse it; the rest is not kept.
      for await (const chunk of request as AsyncIterable<Buffer>) { size += chunk.length; if (size - chunk.length <= MAX_BODY) chunks.push(chunk); }
      const header = (name: string): string => { const value = request.headers[name]; return typeof value === "string" ? value : ""; };
      const made = await answer(pool, key, { method: request.method!, url: request.url!, header, body: Buffer.concat(chunks) }, log, budget);
      response.writeHead(made.status, { "content-type": "application/json", "cache-control": "no-store", "x-bm-signature": made.signature });
      response.end(made.body);
    })().catch(() => response.destroy());
  });
  server.requestTimeout = 60_000;
  server.headersTimeout = 10_000;
  return server;
}
