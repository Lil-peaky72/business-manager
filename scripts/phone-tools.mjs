// Uses the app on an emulated Android phone, by the same buttons a person presses.
// For `try-phone.mjs` and `try-joining.mjs`.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const app = "com.businessmanager.mobile";
export const owner = { login: "owner", password: "correct horse battery" };
export const pause = (ms) => new Promise((done) => setTimeout(done, ms));
export const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)} ${text}`);
export const adb = (...args) => execFileSync("adb", args, { encoding: "utf8", maxBuffer: 1 << 26 });
export const shell = (command) => adb("shell", command);
export async function until(what, look, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  let last;
  while (Date.now() < end) {
    try { const found = await look(); if (found) return found; } catch (error) { last = error; }
    await pause(500);
  }
  throw new Error(`waited ${seconds} s for: ${what}${last ? ` (${last.message})` : ""}`);
}
export const need = (true_, what) => { if (!true_) throw new Error(what); say(`ok: ${what}`); };

/** Pictures of what the phone itself shows, with its clock and its buttons. */
export function camera(folder) {
  mkdirSync(folder, { recursive: true });
  let shots = 0;
  return async (name) => {
    await pause(700);
    writeFileSync(join(folder, `${String(++shots).padStart(2, "0")}-${name}.png`), execFileSync("adb", ["exec-out", "screencap", "-p"], { maxBuffer: 1 << 26 }));
  };
}
export const inFront = () => shell("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity' | head -1").trim();
export const back = async () => { shell("input keyevent 4"); await pause(900); };
/** Presses something that belongs to the phone, not to the app. */
export const pressOnPhone = (text) => until(`“${text}” on the phone`, () => {
  shell("uiautomator dump /sdcard/window.xml");
  const found = shell("cat /sdcard/window.xml").match(/<node [^>]*>/g)?.find((node) => node.includes(`text="${text}"`) || node.includes(`content-desc="${text}"`));
  const [, left, top, right, bottom] = found?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.map(Number) ?? [];
  if (right) shell(`input tap ${(left + right) >> 1} ${(top + bottom) >> 1}`);
  return right;
}, 30);
export const running = () => { try { return shell(`pidof ${app}`).trim(); } catch { return ""; } };

let socket;
/** Opens the app and finds its page. Only a trial build lets anyone look inside. */
export async function open() {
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
  // Otherwise a question to a page that is gone would wait for ever.
  const gone = { error: "the page was closed" };
  const mine = socket;
  mine.onclose = () => { for (const done of waiting.values()) done(gone); waiting.clear(); };
  const run = async (code) => {
    if (mine.readyState !== WebSocket.OPEN) throw new Error(gone.error);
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
    call: (command, args = {}) => run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).catch((error) => { throw JSON.stringify(error); })`),
    press: async (text, within = "document") => {
      await until(`the button ${text}`, () => run(`(() => { const button = [...(${within}?.querySelectorAll("button") ?? [])].find((b) => (b.textContent.trim() === ${JSON.stringify(text)} || b.getAttribute("aria-label") === ${JSON.stringify(text)}) && !b.disabled); button?.click(); return !!button; })()`));
      await pause(500);
    },
    type: (label, value) => until(`the field ${label}`, () => run(`(() => { const label = [...document.querySelectorAll("label")].find((l) => l.textContent.trim().startsWith(${JSON.stringify(label)})); const field = document.querySelector(${JSON.stringify(`[aria-label=${JSON.stringify(label)}]`)}) ?? label?.querySelector("input,select,textarea"); if (!field) return false; field.focus(); const kind = field instanceof HTMLSelectElement ? HTMLSelectElement : field instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement; Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(field, ${JSON.stringify(value)}); field.dispatchEvent(new Event(field instanceof HTMLSelectElement ? "change" : "input", { bubbles: true })); return true; })()`)),
    /** Waits until the page has drawn what it shows, and says how long that took. */
    drawn: async (what) => say(`drew ${what} in ${await run("new Promise((done) => { const began = performance.now(); requestAnimationFrame(() => requestAnimationFrame(() => done(Math.round(performance.now() - began)))); })")} ms`),
    fits: () => run("document.documentElement.scrollWidth <= window.innerWidth"),
    reload: async () => { await run("location.reload()"); await pause(2000); },
  };
}

/** What helps to find the reason, when something on the phone did not go as it should. */
export async function explain(error, page) {
  console.error(error.message);
  console.error("in front:", inFront());
  if (page) console.error(await Promise.race([page.run("document.body.innerText"), pause(5000)]).catch(() => "the page did not answer"));
  console.error(adb("logcat", "-b", "crash", "-d").split("\n").slice(-60).join("\n"));
  console.error(adb("logcat", "-d", "-t", "400").split("\n").filter((line) => /RustStdout|AndroidRuntime|Tauri|chromium|DEBUG|businessmanager/i.test(line)).slice(-80).join("\n"));
}
/** Signs in, and waits for the pages behind it. */
export async function signIn(page, who = owner) {
  await page.type("Username", who.login);
  await page.type("Password", who.password);
  await page.press("Sign in");
  await until("the workspace", () => page.run("!!document.querySelector('.app-shell')"), 90);
}
export async function signOut(page) {
  await page.press("Your account");
  await page.press("Sign out", "document.querySelector('.popover-panel')");
  await page.sees("Welcome back");
}
/** Something to sell in the branch of this phone. These screens are tested elsewhere. */
export async function openingStock(page, branchId, piece, quantity) {
  // A branch that the owner opened has its first place already.
  const place = (await page.call("list_locations")).find((row) => row.branchId === branchId)
    ?? await page.call("create_location", { input: { branchId, kind: "shopfloor", name: "Shop", address: null, notes: null } });
  await page.call("create_stock_document", { requestId: "try-phone-stock-1", input: { docType: "opening", locationId: place.id, supplierName: null, reference: null, reason: null, postNow: false, countedAsOf: null, lines: [{ productUnitId: piece, quantity, unitCost: null, direction: null }] } });
}
