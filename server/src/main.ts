import pg from "pg";
import { databaseUrl, serverKey } from "./config.ts";
import { createService } from "./service.ts";

const pool = new pg.Pool({ connectionString: databaseUrl(), max: 10 });
pool.on("error", (error) => console.error(`database connection lost: ${error.name}`));
// TLS is ended by the proxy in front, so this listens on the local machine only by default.
const server = createService(pool, serverKey()).listen(Number(process.env["PORT"] ?? 8787), process.env["HOST"] ?? "127.0.0.1", () => {
  const address = server.address();
  console.log(`listening on ${typeof address === "object" && address ? address.port : address}`);
});
for (const signal of ["SIGINT", "SIGTERM"] as const) process.once(signal, () => server.close(() => void pool.end().then(() => process.exit(0))));
