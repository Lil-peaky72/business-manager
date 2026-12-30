// Starts a real service for the desktop app's own tests, and issues codes on request.
import { createInterface } from "node:readline";
import { issue, keyId, world } from "./helper.ts";

const w = await world();
console.log(w.url);
for await (const line of createInterface({ input: process.stdin })) {
  const [command, businessId, deviceId] = line.trim().split(" ");
  if (command === "stop") break;
  const secret = await issue(w, command === "replace" ? "replace" : "enrol", businessId, deviceId);
  console.log(`BM1-${secret}-${keyId(w.key.publicKey)}`);
}
await w.close();
process.exit(0);
