// Writes the small file that customers' programs read to learn about a new version.
//
//   node scripts/update-file.mjs <installer> <address of the installer> <output> [version]
//
// The signature is read from `<installer>.sig`, which the Tauri tool writes.
import { readFileSync, writeFileSync } from "node:fs";

const [installer, url, output, version] = process.argv.slice(2);
if (!installer || !url || !output) throw new Error("usage: update-file.mjs <installer> <address> <output> [version]");
const notes = JSON.parse(readFileSync("release-notes.json", "utf8"));
const wanted = version ?? JSON.parse(readFileSync("package.json", "utf8")).version;
if (!version && notes.version !== wanted) throw new Error(`release-notes.json is for ${notes.version}, not ${wanted}`);
const list = (lines) => lines.map((line) => `• ${line}`).join("\n");
const signature = readFileSync(`${installer}.sig`, "utf8").trim();
writeFileSync(output, JSON.stringify({
  version: wanted, notes: list(notes.en), notesSw: list(notes.sw), pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature, url } },
}, null, 2));
console.log(`${output}: version ${wanted}`);
