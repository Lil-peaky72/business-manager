// Makes the two files that are pasted into Supabase. `npm run supabase` writes them,
// and `npm run supabase -- --check` says whether they are up to date.
import { readFileSync, writeFileSync } from "node:fs";
import { rolldown } from "rolldown";

const here = (path) => new URL(path, import.meta.url);
const { version } = JSON.parse(readFileSync(here("../node_modules/pg/package.json"), "utf8"));
const bundle = await rolldown({ input: here("../src/edge.ts").pathname, external: ["pg", /^node:/], platform: "node", treeshake: true });
const { output } = await bundle.generate({ format: "esm", minify: false, comments: false });
const note = "Made by `npm run supabase` in the folder `server`. Change the source there, not this file.";
const files = {
  "1-database.sql": `-- ${note}\n-- Paste all of it into the SQL Editor of an empty Supabase project, and press Run.\n${readFileSync(here("../schema/001_init.sql"), "utf8")}`,
  "2-function.ts": `// ${note}\n// Paste all of it into a new Edge Function named "bm", with "Verify JWT" switched off.\n${output[0].code.replaceAll('from "pg"', `from "npm:pg@${version}"`)}`,
};
const old = Object.entries(files).filter(([name, text]) => { try { return readFileSync(here(name), "utf8") !== text; } catch { return true; } });
if (process.argv.includes("--check")) {
  if (old.length) { console.error(`Not up to date: ${old.map(([name]) => name).join(", ")}. Run: npm run supabase`); process.exit(1); }
} else for (const [name, text] of old) { writeFileSync(here(name), text); console.log(`written: ${name}`); }
