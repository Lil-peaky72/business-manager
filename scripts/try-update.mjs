// Drives the installed program through a real update on Windows, by the same
// buttons a person presses. Used by `.github/workflows/update-check.yml`.
//
//   node scripts/try-update.mjs <installed program> <folder with latest.json and later.exe> <notice channel of the installed version>
import { execFileSync, spawn } from "node:child_process";
import { createReadStream, existsSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";

const [program, folder, channel] = process.argv.slice(2);
const began = Math.floor(Date.now() / 1000);
const data = join(process.env.LOCALAPPDATA, "com.businessmanager.desktop");
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)} ${text}`);
async function until(what, look, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  let last;
  while (Date.now() < end) {
    try { const found = await look(); if (found) return found; } catch (error) { last = error; }
    await pause(500);
  }
  throw new Error(`waited ${seconds} s for: ${what}${last ? ` (${last.message})` : ""}`);
}

const asked = [];
createServer((request, response) => {
  asked.push(request.url);
  const file = join(folder, request.url === "/latest.json" ? "latest.json" : "later.exe");
  response.writeHead(200, { "content-length": statSync(file).size });
  createReadStream(file).pipe(response);
}).listen(8765, "127.0.0.1").unref();

const version = () => execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Item '${program}').VersionInfo.ProductVersion`], { encoding: "utf8" }).trim();
const running = () => execFileSync("tasklist", ["/FI", "IMAGENAME eq business-manager.exe", "/NH"], { encoding: "utf8" }).includes("business-manager.exe");
const stop = () => { try { execFileSync("taskkill", ["/IM", "business-manager.exe", "/F", "/T"], { stdio: "ignore" }); } catch { /* it was not open */ } };

/** Finds the page of the open program, and returns ways to use it. Only the
 *  versions built for this check let anyone look inside. */
async function look() {
  const page = await until("the program's page", async () => (await (await fetch("http://127.0.0.1:9222/json")).json()).find((tab) => tab.type === "page" && !tab.url.startsWith("about:")));
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done, no) => { socket.onopen = done; socket.onerror = () => no(new Error("no connection to the page")); });
  let next = 0;
  const waiting = new Map();
  socket.onmessage = ({ data: text }) => { const message = JSON.parse(text); waiting.get(message.id)?.(message); waiting.delete(message.id); };
  const send = (method, params = {}) => new Promise((done) => { const id = ++next; waiting.set(id, done); socket.send(JSON.stringify({ id, method, params })); });
  const run = async (code) => {
    const { result, error } = await send("Runtime.evaluate", { expression: code, awaitPromise: true, returnByValue: true });
    const thrown = result?.exceptionDetails;
    if (error || thrown) throw new Error(JSON.stringify(error ?? thrown.exception?.value ?? thrown.exception?.description ?? thrown));
    return result.result.value;
  };
  await until("the program to start", () => run("!!window.__TAURI_INTERNALS__ && !!document.querySelector('.auth-card, .app-shell')"));
  return {
    run,
    call: (command, args = {}) => run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`),
    press: (text, within = "document") => until(`the button ${text}`, () => run(`(() => { const button = [...${within}.querySelectorAll("button")].find((b) => b.textContent.trim() === ${JSON.stringify(text)} && !b.disabled); button?.click(); return !!button; })()`)),
    picture: async (name) => { const { result } = await send("Page.captureScreenshot"); writeFileSync(join(folder, `${name}.png`), Buffer.from(result.data, "base64")); },
    reload: async () => { await run("location.reload()"); await pause(1500); },
  };
}

try {
  const before = version();
  say(`installed: ${before}`);
  if (before.startsWith("99.")) throw new Error("the later version is already installed");
  spawn(program, [], { detached: true, stdio: "ignore" }).unref();
  let app = await look();
  const owner = { login: "owner", password: "correct horse battery" };
  await app.call("register_business", { registration: { businessName: "Duka la Asha", ownerName: "Asha Ali", ...owner } });
  await app.call("login", owner);
  const unit = await app.call("create_unit", { input: { name: "Piece", symbol: "pc" } });
  await app.call("create_product", { input: { sku: "UNGA-2", name: "Unga 2 kg", description: null, categoryId: null, baseUnitId: unit.id, qtyScale: 0 } });
  await app.reload();
  await app.press("Remind me tomorrow").catch(() => say("no trial notice to close"));

  // The vendor hears that a business started, through the real ntfy.
  const notices = await until("the notice for the vendor", async () => {
    const answer = await (await fetch(`https://ntfy.sh/${channel}/json?poll=1&since=${began}`)).text();
    return answer.trim() && answer.trim().split("\n").map((line) => JSON.parse(line));
  }, 150);
  if (notices.length !== 1 || notices[0].title !== "Started: Duka la Asha") throw new Error(`the notice is not right: ${JSON.stringify(notices)}`);
  say("the vendor was told that a business started");

  // The program finds it by itself, a little after it was opened.
  await until("the message about the new version", () => app.run("document.body.innerText.includes('Version 99.0.0 of Business Manager is ready.')"), 90);
  if (asked.includes("/later.exe")) throw new Error("it was downloaded before anyone agreed");
  await app.picture("1-ready");
  await app.press("Update now", "document.querySelector('.update-bar')");
  await until("the window", () => app.run("!!document.querySelector('dialog[open]')"));
  await app.picture("2-asked");
  await app.press("Update now", "document.querySelector('dialog[open]')");
  say("agreed to the update");

  await until("the new version to be installed", () => version().startsWith("99."), 180);
  say(`installed: ${version()}`);
  await until("the program to open again by itself", running, 60);
  app = await look();
  say("it opened again by itself");
  if (!(await app.call("business_registered"))) throw new Error("the business is gone");
  await app.call("login", owner);
  const products = JSON.stringify(await app.call("list_products", { filter: { search: "UNGA-2", categoryId: null, status: "active" } }));
  if (!products.includes("Unga 2 kg")) throw new Error(`the product is gone: ${products}`);
  await app.reload();
  await until("the open program", () => app.run("document.body.innerText.includes('v99.0.0')"));
  await app.picture("3-after");
  const copies = join(data, "before-update");
  if (!existsSync(copies) || readdirSync(copies).filter((name) => name.endsWith(".db")).length !== 1) throw new Error("the copy of the records is missing");
  say("the business, its product and the copy are there");
} catch (error) {
  console.error(error.message);
  // What was open, for whoever reads this.
  console.error(execFileSync("powershell", ["-NoProfile", "-Command", "Get-CimInstance Win32_Process | Where-Object Name -Match 'business|webview|setup|now|later' | ForEach-Object { $_.Name + ' ' + $_.CommandLine } | Select-Object -Unique | Out-String -Width 400"], { encoding: "utf8" }));
  stop();
  process.exit(1);
}
stop();
process.exit(0);
