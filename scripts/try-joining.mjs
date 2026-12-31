// A phone in another branch joins the main shop, sells, and both see what they
// should. The shop is `the_main_shop_of_a_phone` in crates/business-manager-sync;
// the service is the one that scripts/local-supabase.sh started.
//
//   node scripts/try-joining.mjs <trial.apk> <folder for the pictures> <address of the service> <set-up code>
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { adb, camera, explain, need, open, openingStock, owner, say, signIn, until } from "./phone-tools.mjs";

const [apk, folder, address, code] = process.argv.slice(2);
const picture = camera(folder);
// The shop and this script tell each other how far they are through files.
const between = mkdtempSync(join(tmpdir(), "joining-"));
const shop = spawn("cargo", ["test", "--manifest-path", "crates/business-manager-sync/Cargo.toml", "--test", "live", "--", "--ignored", "--exact", "the_main_shop_of_a_phone", "--nocapture"], { stdio: "inherit", env: { ...process.env, BM_SHOP_FOLDER: between, BM_SHOP_URL: address, BM_SHOP_CODE: code } });
let left;
shop.on("exit", (result) => { left = result; });
const fromShop = (name) => until(`the main shop to say “${name}”`, () => existsSync(join(between, name)) && readFileSync(join(between, name), "utf8"), 180);

let page;
try {
  adb("install", "-r", apk);
  // The phone reaches the service of this computer under its own address.
  const { port } = new URL(address);
  adb("reverse", `tcp:${port}`, `tcp:${port}`);
  const invitation = await fromShop("invitation");
  page = await open();
  await page.run("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Join my business')).click()");
  await page.type("Invitation", `Habari Asha, fungua hii:\n${invitation}\nAsante`);
  await page.type("Owner's password on this phone", owner.password);
  await page.type("Type it again", owner.password);
  await picture("join");
  need(await page.fits(), "the invitation fits the width of the phone");
  await page.press("Join");
  await page.sees("Welcome back", 90);
  await signIn(page);
  await page.sees("Your trial ends in");
  await page.press("Remind me tomorrow");
  say("joined and signed in");

  // What the main shop sells is here, and none of what it did.
  const search = (text) => page.call("list_products", { filter: { search: text, categoryId: null, status: "active" } });
  const found = JSON.stringify(await search("SODA"));
  need(found.includes("Product SODA"), "the products of the main shop are on the phone");
  const branch = (await page.call("list_branches")).find((row) => row.name === "Arusha");
  const { id } = JSON.parse(found).items[0];
  const piece = (await page.call("get_product", { id })).units.find((unit) => unit.isBase);
  await openingStock(page, branch.id, piece.id, "10");
  await page.reload();
  await page.press("Sales", "document.querySelector('.phone-tabs')");
  await page.type("Product, line 1", "SODA");
  await page.type("Quantity, line 1", "3");
  await page.sees("TZS 3,000");
  await page.press("Complete sale");
  await page.sees("ARUSHA-SAL-000001");
  await picture("sold-in-arusha");

  const exchange = async () => {
    await page.press("More", "document.querySelector('.phone-tabs')");
    await page.press("Business Settings", "document.querySelector('.sidebar')");
    await page.press("Computers", "document.querySelector('.module-tabs')");
    await page.press("Exchange now");
    await page.sees("Up to date with your other");
    await until("everything to be sent", async () => (await page.call("sync_status")).waiting === 0);
  };
  await exchange();
  await picture("exchanged");
  await page.press("More", "document.querySelector('.phone-tabs')");
  await page.press("Reports", "document.querySelector('.sidebar')");
  await page.sees("All reports");
  need(!(await page.shows("All branches")), "the phone does not offer the figures of the other branches");
  writeFileSync(join(between, "phone sold"), "");

  // The shop looks at all branches, and adds a product.
  say(`the main shop sees: ${await fromShop("all branches")}`);
  await exchange();
  await until("the new product of the main shop", async () => JSON.stringify(await search("OIL")).includes("Product OIL"));
  say("ok: a new product of the main shop reaches the phone");
  await until("the main shop to finish", () => left !== undefined);
  need(left === 0, "the main shop is satisfied");
  say("everything worked");
} catch (error) {
  shop.kill();
  await picture("problem").catch(() => {});
  await explain(error, page);
  process.exit(1);
}
process.exit(0);
