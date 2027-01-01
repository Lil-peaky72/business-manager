const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AuditPanel } from "./AuditPanel";
import { accessOf, type ScreenProps } from "../access";
import { Loaded, useLoad } from "../ui";
import { SalesModule } from "../sales/SalesModule";
import { myPermissions } from "./api";
import { InventoryModule } from "./InventoryModule";

const ALL = ["product.view", "product.create", "product.update", "product.deactivate", "category.manage", "price.view", "price.update", "warehouse.view", "warehouse.manage", "branch.create", "stock.view", "stock.opening", "stock.receive", "stock.transfer", "stock.count", "stock.adjust.create", "stock.adjust.approve", "stock.reverse"];
const units = [
  { id: "pu-1", unitId: "u-1", unitName: "Bottle", symbol: "btl", factorNum: 1, factorDen: 1, forSale: true, forPurchase: true, isBase: true, barcode: "600100" },
  { id: "pu-2", unitId: "u-2", unitName: "Crate", symbol: "crt", factorNum: 24, factorDen: 1, forSale: true, forPurchase: true, isBase: false, barcode: null },
];
const product = { id: "p-1", sku: "S-1", name: "Soda", description: "", categoryId: null, categoryName: null, baseUnitId: "u-1", baseUnitName: "Bottle", baseUnitSymbol: "btl", qtyScale: 0, isActive: true, version: 1 };
const location = (id: string, name: string) => ({ id, branchId: "b-1", branchName: "Main", kind: "warehouse", name, address: "", notes: "", isActive: true, version: 1, stockedProducts: 0 });
const document = { id: "d-1", number: "MAIN-ADJ-000001", docType: "adjustment", status: "pending", locationId: "l-1", locationName: "Store", supplierName: "", reference: "", reason: "Broken", businessDate: "2026-12-29", createdByName: "Clerk", decidedByName: null, decisionNote: null, reversedByName: null, reversalReason: null, lineCount: 1, lines: [], canApprove: true, canReject: true, canReverse: false };

type Handler = (args: Record<string, unknown>) => unknown;
let handlers: Record<string, Handler>;
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, any>);

beforeEach(() => {
  handlers = {
    my_permissions: () => ({ isOwner: true, inCharge: true, any: ALL, businessWide: ALL, currency: "TZS", today: "2026-12-29" }),
    list_categories: () => [{ id: "c-1", name: "Drinks", parentId: null, isActive: true, version: 1, path: "Drinks", depth: 1, productCount: 0 }, { id: "c-2", name: "Soda", parentId: "c-1", isActive: true, version: 1, path: "Drinks / Soda", depth: 2, productCount: 0 }],
    list_units: () => [{ id: "u-1", name: "Bottle", symbol: "btl" }, { id: "u-2", name: "Crate", symbol: "crt" }],
    list_products: () => ({ items: [product], hasMore: false }),
    product_options: () => [{ ...product, units }],
    get_product: () => ({ ...product, baseLocked: true, units }),
    list_prices: () => [], list_branches: () => [{ id: "b-1", code: "MAIN", name: "Main", isActive: true }],
    list_locations: () => [location("l-1", "Store"), location("l-2", "Shop")],
    list_balances: () => ({ items: [], hasMore: false }), list_movements: () => ({ items: [], hasMore: false }),
    list_stock_documents: () => [document], list_transfers: () => [],
  };
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => {
    const handler = handlers[command];
    if (!handler) throw `unexpected command ${command}`;
    return handler(args);
  });
});
afterEach(() => { cleanup(); invokeMock.mockReset(); });

const notify = vi.fn();
const go = vi.fn();
/** Opens a page the way the frame does: permissions first, then the module that holds the tab. */
function Opened({ page }: { page: "sales" | "inventory" }) {
  const me = useLoad(myPermissions, []);
  return <Loaded from={me}>{(granted) => { const props: ScreenProps = { access: accessOf(granted), notify, go }; return page === "sales" ? <SalesModule {...props} tab="products" /> : <InventoryModule {...props} />; }}</Loaded>;
}
const inSales = ["Products", "Categories & units", "Prices"];
const show = async (tab?: string) => {
  notify.mockReset();
  const sales = tab !== undefined && inSales.includes(tab);
  render(<Opened page={sales ? "sales" : "inventory"} />);
  await screen.findByRole("tablist", { name: sales ? "Sales and products" : "Inventory" });
  if (tab) fireEvent.click(screen.getByRole("tab", { name: tab }));
};
const click = async (name: string | RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
const type = async (label: string, value: string) => fireEvent.change(await screen.findByLabelText(label), { target: { value } });
const submit = (name: string) => fireEvent.submit(screen.getByRole("button", { name }).closest("form")!);

describe("products", () => {
  it("saves a scanned barcode for one pack", async () => {
    handlers.set_product_barcode = () => { throw { code: "invalid", field: "barcode", message: "This barcode already belongs to Sugar (Bag)." }; };
    await show("Products");
    await click("Open Soda");
    await type("Barcode of Crate", "600124");
    fireEvent.keyDown(screen.getByLabelText("Barcode of Crate"), { key: "Enter" });
    expect(await screen.findByText("This barcode already belongs to Sugar (Bag).")).toBeTruthy();
    expect(calls("set_product_barcode")).toEqual([{ id: "pu-2", barcode: "600124" }]);
    fireEvent.blur(screen.getByLabelText("Barcode of Bottle"));
    expect(calls("set_product_barcode")).toHaveLength(1);
  });

  it("shows the rows to correct, and imports only a list without mistakes", async () => {
    const good = { rows: 2, added: 2, skipped: 0, newCategories: 1, newUnits: 0, prices: 2, stockLines: 2, debts: 0, debtsTotal: null, ignoredColumns: ["Shelf"], problems: [], done: false };
    const answers = [{ ...good, problems: [{ row: 3, column: "Selling price", message: "Enter an amount, such as 12500." }] }, good, { ...good, done: true }];
    handlers.choose_import_file = () => "C:\\lists\\goods.xlsx";
    handlers.import_list = () => answers.shift();
    await show("Products");
    await click("Import from Excel");
    await click("Choose file");
    expect(await screen.findByText("Selling price")).toBeTruthy();
    expect(screen.getByText("goods.xlsx")).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: /^Import 2 products$/ }).disabled).toBe(true);
    await click("Choose again");
    expect(await screen.findByText("Ready to add 2 products")).toBeTruthy();
    expect(screen.getByText("Not used: Shelf")).toBeTruthy();
    await click("Import 2 products");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("2 products imported."));
    expect(calls("import_list").map((call) => call.commit)).toEqual([false, false, true]);
    expect(calls("import_list")[2]).toEqual({ path: "C:\\lists\\goods.xlsx", options: { kind: "products", locationId: "l-1", branchId: null }, commit: true });
  });

  it("creates a product from the form and opens it", async () => {
    handlers.create_product = () => ({ ...product, baseLocked: false, units });
    await show("Products");
    await click("＋ Add product");
    await type("SKU", " S-1 ");
    await type("Product name", "Soda");
    await type("Base unit", "u-1");
    submit("Save product");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("Soda added."));
    expect(calls("create_product")[0]?.input).toEqual({ sku: "S-1", name: "Soda", description: null, categoryId: null, reorderLevel: null, barcode: null, baseUnitId: "u-1", qtyScale: 0 });
    expect(await screen.findByText("1 Crate = 24 Bottle")).toBeTruthy();
  });

  it("shows a refusal beside its field and keeps the form", async () => {
    handlers.create_product = () => { throw { code: "invalid", message: "SKU can use letters.", field: "sku" }; };
    await show("Products");
    await click("＋ Add product");
    await type("SKU", "?");
    submit("Save product");
    expect((await screen.findByRole("alert")).textContent).toBe("SKU can use letters.");
    expect((screen.getByLabelText("SKU") as HTMLInputElement).value).toBe("?");
    expect(notify).not.toHaveBeenCalled();
  });

  it("keeps the base unit when stock depends on it", async () => {
    handlers.update_product = () => ({ ...product, baseLocked: true, units });
    await show("Products");
    await click("Open Soda");
    await click("Edit product");
    expect((screen.getByLabelText("Base unit") as HTMLSelectElement).disabled).toBe(true);
    submit("Save changes");
    await waitFor(() => expect(calls("update_product")[0]).toMatchObject({ id: "p-1", version: 1, input: { baseUnitId: "u-1", qtyScale: 0 } }));
  });

  it("filters through the backend", async () => {
    await show("Products");
    await type("Search products", "sod");
    fireEvent.change(screen.getByLabelText("Status filter"), { target: { value: "all" } });
    await waitFor(() => expect(calls("list_products").at(-1)?.filter).toEqual({ search: "sod", categoryId: "", status: "all" }));
  });
});

describe("categories, prices and locations", () => {
  it("never offers a category its own subtree as parent", async () => {
    handlers.update_category = () => ({});
    await show("Categories & units");
    fireEvent.click((await screen.findAllByRole("button", { name: "Edit" }))[0]!);
    const options = within(screen.getByLabelText("Parent category")).getAllByRole("option").map((option) => option.textContent);
    expect(options).toEqual(["None (top level)"]);
    await type("Category name", "Beverages");
    submit("Save category");
    await waitFor(() => expect(calls("update_category")[0]).toEqual({ id: "c-1", version: 1, input: { name: "Beverages", parentId: null } }));
  });

  it("sends a quantity break as exact text", async () => {
    handlers.set_price = () => ({});
    await show("Prices");
    await type("Product", "S-1");
    await click("＋ Set price");
    await type("Selling unit", "pu-2");
    await type("Price per unit (TZS)", "13,500.50");
    await type("Minimum quantity", "10");
    submit("Save price");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("Price saved."));
    expect(calls("set_price")[0]).toMatchObject({ requestId: expect.stringMatching(/^[0-9a-f]{32}$/), input: { productUnitId: "pu-2", minQuantity: "10", unitPrice: "13,500.50", validFrom: "2026-12-29", validTo: null } });
  });

  it("creates a location in a branch", async () => {
    handlers.create_location = () => location("l-3", "Annex");
    await show("Warehouses & locations");
    await click("＋ Add location");
    await type("Location name", "Annex");
    submit("Save location");
    await waitFor(() => expect(calls("create_location")[0]?.input).toMatchObject({ branchId: "b-1", kind: "warehouse", name: "Annex" }));
  });
});

describe("inventory", () => {
  it("receives stock once, even on a double submission", async () => {
    let finish: (value: unknown) => void = () => {};
    handlers.create_stock_document = () => new Promise((resolve) => { finish = resolve; });
    await show();
    await click("Receive stock");
    await type("Product, line 1", "S-1");
    await type("Unit, line 1", "pu-2");
    await type("Quantity, line 1", "5");
    submit("Post receipt");
    fireEvent.submit((await screen.findByRole("button", { name: "Posting…" })).closest("form")!);
    expect(calls("create_stock_document")).toHaveLength(1);
    finish({ ...document, number: "MAIN-RCV-000001", status: "posted" });
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-RCV-000001 posted."));
    expect(calls("create_stock_document")[0]?.input).toMatchObject({ docType: "receipt", locationId: "l-1", lines: [{ productUnitId: "pu-2", quantity: "5" }] });
  });

  it("explains insufficient stock and retries with the same request", async () => {
    handlers.dispatch_transfer = () => { throw { code: "insufficient_stock", message: "Not enough stock of Soda at Store: 2 btl available.", field: null }; };
    await show();
    await click("Transfer");
    submit("Dispatch transfer");
    expect((await screen.findByRole("alert")).textContent).toMatch(/Line 1/);
    expect(calls("dispatch_transfer")).toHaveLength(0);
    await type("Product, line 1", "S-1");
    await type("Quantity, line 1", "9");
    submit("Dispatch transfer");
    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/2 btl available/));
    submit("Dispatch transfer");
    await waitFor(() => expect(calls("dispatch_transfer")).toHaveLength(2));
    expect(calls("dispatch_transfer")[0]?.requestId).toBe(calls("dispatch_transfer")[1]?.requestId);
    expect(calls("dispatch_transfer")[0]?.input).toMatchObject({ fromLocationId: "l-1", toLocationId: "l-2" });
  });

  it("counts against the moment the sheet was opened", async () => {
    handlers.stock_position = () => ({ asOf: 42, items: [{ productId: "p-1", onHand: "17" }] });
    handlers.create_stock_document = () => document;
    await show();
    await click("Count");
    await type("Counted Soda", "15");
    submit("Submit count");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-ADJ-000001 submitted for approval."));
    expect(calls("create_stock_document")[0]?.input).toMatchObject({ docType: "count", countedAsOf: 42, postNow: false, lines: [{ productUnitId: "pu-1", quantity: "15" }] });
  });

  it("rejects a pending adjustment with a reason", async () => {
    handlers.reject_stock_document = () => document;
    await show();
    fireEvent.click(await screen.findByRole("tab", { name: "Entries & approvals" }));
    await click("Reject");
    await type("Reason", "Recount first");
    fireEvent.submit(screen.getByLabelText("Reason").closest("form")!);
    await waitFor(() => expect(calls("reject_stock_document")[0]).toEqual({ id: "d-1", note: "Recount first" }));
  });

  it("offers a retry when loading fails", async () => {
    let fail = true;
    handlers.list_balances = () => { if (fail) throw { code: "storage", message: "The local data operation failed.", field: null }; return { items: [], hasMore: false }; };
    await show();
    expect((await screen.findByRole("alert")).textContent).toMatch(/local data operation failed/);
    fail = false;
    await click("Try again");
    expect(await screen.findByText("No stock to show")).toBeTruthy();
  });
});

it("shows an error instead of a page when permissions cannot be read", async () => {
  handlers.my_permissions = () => { throw { code: "unavailable", message: "The local database is not available.", field: null }; };
  render(<Opened page="inventory" />);
  expect((await screen.findByRole("alert")).textContent).toMatch(/not available/);
});

describe("permissions", () => {
  const as = (codes: string[]) => { handlers.my_permissions = () => ({ isOwner: false, any: codes, businessWide: codes, currency: "TZS", today: "2026-12-29" }); };

  it("shows a cashier only products and prices, without editing", async () => {
    as(["product.view", "price.view"]);
    await show("Products");
    expect(within(screen.getByRole("tablist", { name: "Sales and products" })).getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["Products", "Categories & units", "Prices"]);
    await screen.findByText("Soda");
    expect(screen.queryByRole("button", { name: "＋ Add product" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open Soda" }));
    await screen.findByText("1 Crate = 24 Bottle");
    expect(screen.queryByRole("button", { name: /Edit|Deactivate|Add unit|Retire/ })).toBeNull();
    expect(calls("list_balances")).toHaveLength(0);
  });

  it("offers a clerk only their stock actions and no self-approval", async () => {
    as(["product.view", "warehouse.view", "stock.view", "stock.receive", "stock.adjust.create"]);
    await show();
    const bar = await screen.findByRole("group", { name: "Stock actions" });
    expect(within(bar).getAllByRole("button").map((button) => button.textContent)).toEqual(["Receive stock", "Adjust"]);
    await click("Adjust");
    expect(screen.queryByLabelText(/Approve and post now/)).toBeNull();
  });
});

describe("audit history", () => {
  const event = { id: "e-1", occurredAt: "2026-12-29T10:00:00Z", localTime: "2026-12-29 13:00", action: "product.updated", category: "products", actorUserId: "user-1", actorName: "Asha", entityType: "product", entityId: "p-1", entityLabel: "S-1 · Soda", branchName: "Main", reason: null, before: { name: "Old name", active: true }, after: { name: "Soda", active: true }, hashHex: "ab12" };
  beforeEach(() => {
    handlers.audit_actors = () => [{ userId: "user-1", name: "Asha" }];
    handlers.search_audit = () => ({ events: [event], hasMore: true });
  });

  it("filters by action, employee, date and text, then pages", async () => {
    render(<AuditPanel />);
    await screen.findByText("Product details updated");
    await screen.findByRole("option", { name: "Asha" });
    await type("Search", "soda");
    await type("Action", "products");
    await type("Employee", "user-1");
    await type("From", "2026-12-01");
    await type("To", "2026-12-31");
    const filter = { search: "soda", category: "products", actorUserId: "user-1", dateFrom: "2026-12-01", dateTo: "2026-12-31", limit: 50 };
    await waitFor(() => expect(calls("search_audit").at(-1)?.filter).toEqual({ ...filter, offset: 0 }));
    await click("Older →");
    await waitFor(() => expect(calls("search_audit").at(-1)?.filter).toEqual({ ...filter, offset: 50 }));
  });

  it("shows the affected record and what changed", async () => {
    render(<AuditPanel />);
    await click("Details");
    expect(screen.getByText("Old name").closest("tr")?.className).toBe("changed");
    expect(screen.getByText("Active").closest("tr")?.className).toBe("");
    expect(screen.getByText("p-1")).toBeTruthy();
  });

  it("reports a denied reader instead of an empty history", async () => {
    handlers.search_audit = () => { throw { code: "permission_denied", message: "You do not have permission to do this.", field: null }; };
    render(<AuditPanel />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/do not have permission/);
  });
});
