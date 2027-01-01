// Uses the app on an emulated Android phone, by the same buttons a person
// presses. Used by `.github/workflows/android.yml`.
//
//   node scripts/try-phone.mjs <trial.apk> <folder for the pictures> <notice channel of the trial build>
import { execFileSync } from "node:child_process";
import { adb, app, back, camera, explain, inFront, need, open, openingStock, owner, pause, pressOnPhone, running, say, shell, signIn, until } from "./phone-tools.mjs";

const [apk, folder, channel] = process.argv.slice(2);
const began = Math.floor(Date.now() / 1000);
const picture = camera(folder);
let page;
try {
  adb("install", "-r", apk);
  say("installed");
  page = await open();
  await picture("first-screen");

  // A new business, by the form.
  await page.run("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Start a new business')).click()");
  await page.type("Business name", "Duka la Asha");
  await page.type("Owner full name", "Asha Ali");
  await page.type("Owner username", owner.login);
  await page.type("Password", owner.password);
  await page.type("Type it again", owner.password);
  await page.press("Create business workspace");
  await page.sees("Welcome back", 90);
  await signIn(page);
  await page.sees("Your trial ends in");
  await picture("trial");
  await page.press("Remind me tomorrow");
  say("registered and signed in");

  // What the shop sells. These screens are tested elsewhere; this is only to have something to sell.
  const { today } = await page.call("my_permissions");
  const unit = await page.call("create_unit", { input: { name: "Piece", symbol: "pc" } });
  const branch = (await page.call("list_branches"))[0];
  const product = await page.call("create_product", { input: { sku: "UNGA-2", name: "Unga 2 kg", description: null, categoryId: null, baseUnitId: unit.id, qtyScale: 0 } });
  const piece = product.units?.find((u) => u.isBase) ?? (await page.call("get_product", { id: product.id })).units.find((u) => u.isBase);
  await page.call("set_price", { requestId: "try-phone-price-1", input: { productUnitId: piece.id, minQuantity: null, unitPrice: "4500", validFrom: today, validTo: null } });
  await openingStock(page, branch.id, piece.id, "240");
  await page.reload();
  await page.sees("Welcome back, Asha");
  await picture("dashboard");
  need(await page.fits(), "the dashboard fits the width of the phone");
  await page.drawn("the dashboard");
  await page.press("＋ Write a notice");
  await page.drawn("the form for a notice");
  await page.type("Notice", "Karibu! Tunafungua saa 2.");
  await page.drawn("what was typed");
  await picture("write-a-notice");
  await page.press("Post notice");
  await page.sees("For the whole business");
  need(await page.fits(), "the notice board fits the width of the phone");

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

  // The money of that sale is in the till, and an expense takes some out. A new
  // business has kinds of expense to choose from without making them first.
  await page.press("More", "document.querySelector('.phone-tabs')");
  await page.press("Cash & Expenses", "document.querySelector('.sidebar')");
  await page.sees("TZS 13,500");
  await picture("money-after-the-sale");
  await page.press("Expenses", "document.querySelector('.module-tabs')");
  await page.press("＋ Record expense");
  const rent = (await page.call("list_expense_categories")).find((row) => row.name === "Rent");
  await page.type("What was it for?", rent.id);
  await page.type("Amount", "1000");
  await picture("expense");
  need(await page.fits(), "the expense fits the width of the phone");
  await page.press("Record", "document.querySelector('.form-panel')");
  await page.sees("EXP-000001");
  await page.press("Accounts", "document.querySelector('.module-tabs')");
  await page.sees("TZS 12,500");
  say("the balance followed the sale and the expense");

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
  await signIn(page);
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
  await signIn(page);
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
  await picture("problem").catch(() => {});
  await explain(error, page);
  process.exit(1);
}
process.exit(0);
