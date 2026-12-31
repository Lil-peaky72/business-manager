// Uses the app on an emulated Android phone, by the same buttons a person
// presses. Used by `.github/workflows/android.yml`.
//
//   node scripts/try-phone.mjs <trial.apk> <folder for the pictures> <notice channel of the trial build>
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [apk, folder, channel] = process.argv.slice(2);
const app = "com.businessmanager.mobile";
const began = Math.floor(Date.now() / 1000);
mkdirSync(folder, { recursive: true });
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)} ${text}`);
const adb = (...args) => execFileSync("adb", args, { encoding: "utf8", maxBuffer: 1 << 26 });
const shell = (command) => adb("shell", command);
async function until(what, look, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  let last;
  while (Date.now() < end) {
    try { const found = await look(); if (found) return found; } catch (error) { last = error; }
    await pause(500);
  }
  throw new Error(`waited ${seconds} s for: ${what}${last ? ` (${last.message})` : ""}`);
}
const need = (true_, what) => { if (!true_) throw new Error(what); say(`ok: ${what}`); };

let shots = 0;
/** What the phone itself shows, with its clock and its buttons. */
async function picture(name) {
  await pause(700);
  writeFileSync(join(folder, `${String(++shots).padStart(2, "0")}-${name}.png`), execFileSync("adb", ["exec-out", "screencap", "-p"], { maxBuffer: 1 << 26 }));
}
const inFront = () => shell("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity' | head -1").trim();
const back = async () => { shell("input keyevent 4"); await pause(900); };
/** Presses something that belongs to the phone, not to the app. */
const pressOnPhone = (text) => until(`“${text}” on the phone`, () => {
  shell("uiautomator dump /sdcard/window.xml");
  const found = shell("cat /sdcard/window.xml").match(/<node [^>]*>/g)?.find((node) => node.includes(`text="${text}"`) || node.includes(`content-desc="${text}"`));
  const [, left, top, right, bottom] = found?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.map(Number) ?? [];
  if (right) shell(`input tap ${(left + right) >> 1} ${(top + bottom) >> 1}`);
  return right;
}, 30);
const running = () => { try { return shell(`pidof ${app}`).trim(); } catch { return ""; } };

let socket;
/** Opens the app and finds its page. Only a trial build lets anyone look inside. */
async function open() {
  socket?.close();
  shell(`am start -n ${app}/.MainActivity`);
  await until("the app to start", running, 60);
  const pages = await until("the app's page", async () => {
    adb("forward", "tcp:9223", `localabstract:webview_devtools_remote_${running()}`);
    const found = await (await fetch("http://127.0.0.1:9223/json")).json();
    return found.find((page) => page.type === "page" && page.url.includes("tauri.localhost") && JSON.parse(page.description || "{}").attached);
  }, 90);
  socket = new WebSocket(pages.webSocketDebuggerUrl);
  await new Promise((done, no) => { socket.onopen = done; socket.onerror = () => no(new Error("no connection to the page")); });
  let next = 0;
  const waiting = new Map();
  socket.onmessage = ({ data }) => { const message = JSON.parse(data); waiting.get(message.id)?.(message); waiting.delete(message.id); };
  const run = async (code) => {
    const { result, error } = await new Promise((done) => { const id = ++next; waiting.set(id, done); socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression: code, awaitPromise: true, returnByValue: true, userGesture: true } })); });
    const thrown = result?.exceptionDetails;
    if (error || thrown) throw new Error(JSON.stringify(error ?? thrown.exception?.value ?? thrown.exception?.description ?? thrown));
    return result.result.value;
  };
  await until("the first screen", () => run("!!window.__TAURI_INTERNALS__ && !!document.querySelector('.auth-card, .app-shell')"));
  const shows = (text) => run(`document.body.innerText.toLowerCase().includes(${JSON.stringify(text.toLowerCase())})`);
  return {
    run, shows,
    sees: (text, seconds) => until(`“${text}” on the screen`, () => shows(text), seconds),
    call: (command, args = {}) => run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`),
    press: async (text, within = "document") => {
      await until(`the button ${text}`, () => run(`(() => { const button = [...(${within}?.querySelectorAll("button") ?? [])].find((b) => (b.textContent.trim() === ${JSON.stringify(text)} || b.getAttribute("aria-label") === ${JSON.stringify(text)}) && !b.disabled); button?.click(); return !!button; })()`));
      await pause(500);
    },
    type: (label, value) => until(`the field ${label}`, () => run(`(() => { const label = [...document.querySelectorAll("label")].find((l) => l.textContent.trim().startsWith(${JSON.stringify(label)})); const field = document.querySelector('[aria-label=${JSON.stringify(label)}]') ?? label?.querySelector("input,select,textarea"); if (!field) return false; field.focus(); const kind = field instanceof HTMLSelectElement ? HTMLSelectElement : field instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement; Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(field, ${JSON.stringify(value)}); field.dispatchEvent(new Event(field instanceof HTMLSelectElement ? "change" : "input", { bubbles: true })); return true; })()`)),
    fits: () => run("document.documentElement.scrollWidth <= window.innerWidth"),
    reload: async () => { await run("location.reload()"); await pause(2000); },
  };
}

let page;
try {
  adb("install", "-r", apk);
  say("installed");
  page = await open();
  await picture("first-screen");

  // A new business, by the form.
  const owner = { login: "owner", password: "correct horse battery" };
  await page.run("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Set up a new business')).click()");
  await page.type("Business name", "Duka la Asha");
  await page.type("Owner full name", "Asha Ali");
  await page.type("Owner username", owner.login);
  await page.type("Password", owner.password);
  await page.type("Type it again", owner.password);
  await page.press("Create business workspace");
  await page.sees("Welcome back", 90);
  await page.type("Username", owner.login);
  await page.type("Password", owner.password);
  await page.press("Sign in");
  await until("the workspace", () => page.run("!!document.querySelector('.app-shell')"), 90);
  await page.sees("Your trial ends in");
  await picture("trial");
  await page.press("Remind me tomorrow");
  say("registered and signed in");

  // What the shop sells. These screens are tested elsewhere; this is only to have something to sell.
  const { today } = await page.call("my_permissions");
  const unit = await page.call("create_unit", { input: { name: "Piece", symbol: "pc" } });
  const branch = (await page.call("list_branches"))[0];
  const shop = await page.call("create_location", { input: { branchId: branch.id, kind: "shopfloor", name: "Shop", address: null, notes: null } });
  const product = await page.call("create_product", { input: { sku: "UNGA-2", name: "Unga 2 kg", description: null, categoryId: null, baseUnitId: unit.id, qtyScale: 0 } });
  const piece = product.units?.find((u) => u.isBase) ?? (await page.call("get_product", { id: product.id })).units.find((u) => u.isBase);
  await page.call("set_price", { requestId: "try-phone-price-1", input: { productUnitId: piece.id, minQuantity: null, unitPrice: "4500", validFrom: today, validTo: null } });
  await page.call("create_stock_document", { requestId: "try-phone-stock-1", input: { docType: "opening", locationId: shop.id, supplierName: null, reference: null, reason: null, postNow: false, countedAsOf: null, lines: [{ productUnitId: piece.id, quantity: "240", unitCost: null, direction: null }] } });
  await page.reload();
  await page.sees("Welcome back, Asha");
  await picture("dashboard");
  need(await page.fits(), "the dashboard fits the width of the phone");

  // A sale, by the buttons, without internet. Losing the SIM card's signal must not close the page.
  await page.run("window.stillHere = true");
  shell("cmd connectivity airplane-mode enable");
  await pause(4000);
  need(await page.run("window.stillHere === true && document.visibilityState === 'visible'"), "the page stays open when the signal is lost");
  await page.press("Sales", "document.querySelector('.phone-tabs')");
  await page.type("Product, line 1", "UNGA-2");
  await page.type("Quantity, line 1", "3");
  await page.sees("TZS 13,500");
  await picture("sale-with-keyboard");
  await page.press("Complete sale");
  await page.sees("SAL-000001");
  await picture("sold");
  need(await page.fits(), "the sale fits the width of the phone");
  await page.press("Receipt");
  await picture("receipt");
  await page.press("Print", "document.querySelector('dialog[open]')");
  await until("the phone's print window", () => /print/i.test(inFront()), 30);
  // The phone can always print to a file, which shows how the paper will look.
  await pressOnPhone("Select a printer");
  await pressOnPhone("Save as PDF");
  await pause(5000);
  await picture("print-window");
  await back();
  await until("the app again", () => inFront().includes(app), 20);
  await page.run("document.querySelector('dialog[open]')?.close()");
  say("sold and printed without internet");

  // The phone's own back button goes to the page before, and does not close the app.
  await page.reload();
  const goesBack = async () => {
    await page.press("Dashboard", "document.querySelector('.phone-tabs')");
    await page.press("Customers", "document.querySelector('.phone-tabs')");
    await back();
    need(inFront().includes(app) && await page.run("document.querySelector('.phone-tabs .active')?.textContent") === "Dashboard", "the back button returns to the Dashboard");
  };
  await goesBack();

  // Android may close the window of an app that is not in front, and make it again.
  shell("settings put global always_finish_activities 1");
  const program = running();
  shell("input keyevent 3");
  await until("the phone's own first page", () => !inFront().includes(app), 20);
  await pause(3000);
  shell("settings put global always_finish_activities 0");
  page = await open();
  need(running() === program, "the program went on while its window was closed");
  await until("the workspace", () => page.run("!!document.querySelector('.app-shell')"), 60);
  await picture("opened-again");
  // The page starts under the clock, not behind it.
  need(await page.run("window.innerHeight * devicePixelRatio < screen.height * devicePixelRatio - 60"), "the page keeps clear of the clock");
  await goesBack();
  await page.press("More", "document.querySelector('.phone-tabs')");
  await picture("menu");

  // A backup leaves the phone.
  const { id, code } = await page.call("new_recovery_code");
  await page.call("confirm_recovery_code", { id, code });
  await page.press("Business Settings", "document.querySelector('.sidebar')");
  await page.press("Backup & recovery");
  await page.press("Save backup settings");
  await page.sees("Backup settings saved");
  await page.press("Back up now");
  await until("the phone's list of apps to send to", () => /chooser|resolver/i.test(inFront()), 60);
  await picture("send-the-backup");
  await back();
  const status = await page.call("backup_status");
  need(status.backups.length === 1 && status.backups[0].found, "the backup was made");
  const inside = await page.call("inspect_backup", { path: `${status.backups[0].folder}/${status.backups[0].fileName}`, code });
  need(inside.businessName === "Duka la Asha" && inside.sales === 1, "the backup opens with its code and holds the sale");
  await page.sees("Backup saved");
  await picture("backed-up");

  // Closed by the phone, and opened again.
  const first = running();
  shell(`am force-stop ${app}`);
  await until("the app to close", () => !running());
  page = await open();
  need(running() !== first, "the app was closed and opened again");
  await page.sees("Welcome back");
  await page.type("Username", owner.login);
  await page.type("Password", owner.password);
  await page.press("Sign in");
  await until("the workspace", () => page.run("!!document.querySelector('.app-shell')"), 90);
  await page.press("Sales", "document.querySelector('.phone-tabs')");
  await page.press("Sales history");
  await page.sees("SAL-000001");
  await picture("history-after-closing");

  // The records on the phone cannot be read without the key that the phone keeps.
  const kept = shell(`run-as ${app} find . -type f`).split("\n").map((name) => name.trim()).filter((name) => /\/business\.db(-wal)?$/.test(name));
  need(kept.length > 0, `the records are in the app's own folder (${kept.join(", ")})`);
  for (const name of kept) {
    const inside = execFileSync("adb", ["exec-out", `run-as ${app} cat ${name}`], { maxBuffer: 1 << 28 }).toString("latin1");
    need(!inside.startsWith("SQLite format") && !inside.includes("Duka la Asha"), `${name} is locked (${inside.length} bytes)`);
  }

  // The backup brings the records back, chosen from the phone's own files.
  const elsewhere = `duka-${Date.now()}.bmbackup`;
  shell(`cp '${status.backups[0].folder}/${status.backups[0].fileName}' /sdcard/Download/${elsewhere}`);
  await page.press("More", "document.querySelector('.phone-tabs')");
  await page.press("Business Settings", "document.querySelector('.sidebar')");
  await page.press("Backup & recovery");
  await page.press("Restore…");
  await page.press("Choose…");
  await until("the phone's files", () => !inFront().includes(app), 30);
  await pause(2000);
  await pressOnPhone("Show roots");
  await pause(1000);
  await pressOnPhone("Downloads");
  await pause(2000);
  await picture("choose-the-backup");
  await pressOnPhone(elsewhere);
  await until("the app again", () => inFront().includes(app), 20);
  await until("the chosen file", () => page.run(`[...document.querySelectorAll("input")].some((field) => field.value === ${JSON.stringify(elsewhere)})`));
  await page.type("Recovery code", code);
  await page.press("Open backup");
  await page.sees("Restore this backup");
  await picture("what-the-backup-holds");
  await page.press("Restore this backup");
  await page.sees("Backup restored", 90);
  await page.type("Username", owner.login);
  await page.type("Password", owner.password);
  await page.press("Sign in");
  await until("the workspace", () => page.run("!!document.querySelector('.app-shell')"), 90);
  need(JSON.stringify(await page.call("list_products", { filter: { search: "UNGA-2", categoryId: null, status: "active" } })).includes("Unga 2 kg"), "the restored records are there");

  // In Kiswahili.
  shell("cmd connectivity airplane-mode disable");
  await page.run("localStorage.setItem('language', 'sw')");
  await page.reload();
  await page.sees("Mauzo");
  await picture("kiswahili");
  await page.press("Zaidi", "document.querySelector('.phone-tabs')");
  await page.press("Msaada", "document.querySelector('.sidebar')").catch(() => page.run("[...document.querySelectorAll('.side-nav button')].at(-1).click()"));
  await picture("kiswahili-help");
  await page.run("[...document.querySelectorAll('button')].find((b) => /WhatsApp/.test(b.textContent)).click()");
  await until("WhatsApp's page outside the app", () => !inFront().includes(app), 30);
  await picture("whatsapp-page");

  // The vendor hears that a business started, through the real ntfy.
  shell(`am force-stop ${app}`);
  await until("the app to close", () => !running());
  page = await open();
  const notices = await until("the notice for the vendor", async () => {
    const answer = await (await fetch(`https://ntfy.sh/${channel}/json?poll=1&since=${began}`)).text();
    return answer.trim() && answer.trim().split("\n").map((line) => JSON.parse(line));
  }, 120);
  need(notices.length === 1 && notices[0].title === "Started: Duka la Asha", "one notice arrived: the business started");
  need(!notices[0].message.includes("13,500") && !notices[0].message.includes("Unga"), "the notice says nothing about sales or products");
  say("everything worked");
} catch (error) {
  console.error(error.message);
  console.error("in front:", inFront());
  await picture("problem").catch(() => {});
  if (page) console.error(await Promise.race([page.run("document.body.innerText"), pause(5000)]).catch(() => "the page did not answer"));
  console.error(adb("logcat", "-d", "-t", "400").split("\n").filter((line) => /RustStdout|AndroidRuntime|Tauri|chromium|DEBUG|businessmanager/i.test(line)).slice(-80).join("\n"));
  process.exit(1);
}
process.exit(0);
