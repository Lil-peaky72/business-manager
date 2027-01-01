// Writes the text of a release from release-notes.json, in both languages.
//
//   node scripts/release-notes.mjs <output>
import { readFileSync, writeFileSync } from "node:fs";

const { version, en, sw } = JSON.parse(readFileSync("release-notes.json", "utf8"));
const list = (lines) => lines.map((line) => `- ${line}`).join("\n");
writeFileSync(process.argv[2], `**New customers:** on a Windows computer download \`Business-Manager-${version}-setup.exe\`; on an Android phone the file that ends in \`.apk\`. Everyone else gets this version inside the program.\n\n${list(en)}\n\n${list(sw)}\n`);
