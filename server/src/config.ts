import { readFileSync } from "node:fs";
import { ServerKey } from "./crypto.ts";

const need = (name: string): string => process.env[name] ?? (() => { throw new Error(`${name} is not set`); })();
/** The signing key stays in a file outside the repository, readable only by the service. */
export const serverKey = (): ServerKey => new ServerKey(Buffer.from(readFileSync(need("BM_SERVER_KEY_FILE"), "utf8").trim(), "hex"));
export const databaseUrl = (): string => need("BM_DATABASE_URL");
export const adminDatabaseUrl = (): string => need("BM_ADMIN_DATABASE_URL");
