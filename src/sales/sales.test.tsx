const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { accessOf } from "../access";
import type { Route } from "../navigation";
import { CustomersScreen } from "./CustomersScreen";
import { SalesModule } from "./SalesModule";

const ALL = ["product.view", "sale.view", "sale.create", "sale.post", "sale.discount.override", "payment.receive", "payment.allocate", "payment.reverse", "customer.view", "customer.create", "customer.update", "customer.credit.configure", "return.create", "refund.issue"];
const unit = { id: "pu-1", unitId: "u-1", unitName: "Piece", symbol: "pc", factorNum: 1, factorDen: 1, forSale: true, forPurchase: true, isBase: true, barcode: "600100" };
const crate = { ...unit, id: "pu-2", unitId: "u-2", unitName: "Crate", factorNum: 24, isBase: false, barcode: "600124" };
const product = { id: "p-1", sku: "S-1", name: "Soda", isActive: true, baseUnitSymbol: "pc", qtyScale: 0, units: [unit] };
const juma = { id: "c-1", name: "Juma", phone: "0754", note: "", isActive: true, version: 3, creditAllowed: true, creditLimit: null, owed: "20,000", credit: "500", balance: "19,500" };
const line = { id: "l-1", productId: "p-1", productUnitId: "pu-1", sku: "S-1", productName: "Soda", unitName: "Piece", quantity: "20", listPrice: "1,000", unitPrice: "1,000", discount: "0", total: "20,000", isOverride: false, overrideByName: null, baseUnit: "pc", baseQuantity: "20", returned: "0", returnable: "20", returnableInUnit: "20" };
const sale = {
  id: "s-1", number: "MAIN-SAL-000001", status: "posted", version: 1, branchId: "b-1", branchName: "Main", locationId: "w-1", locationName: "Store", customerId: "c-1", customerName: "Juma", businessDate: "2026-12-29",
  createdByName: "Owner", postedByName: "Owner", currency: "TZS", total: "20,000", returned: "0", outstanding: "20,000", paymentState: "unpaid", returnState: "none", note: "", postedAt: "x", subtotal: "20,000", discount: "0",
  lines: [line], payments: [], returns: [], canEdit: false, canPost: false, canReceivePayment: true, canReturn: true,
};
const quote = (total: string, enoughStock = true) => ({ currency: "TZS", subtotal: total, discount: "0", total, lines: [{ productUnitId: "pu-1", sku: "S-1", productName: "Soda", unitName: "Piece", quantity: "20", listPrice: "1,000", unitPrice: "1,000", discount: "0", total, isOverride: false, available: "50", baseUnit: "pc", enoughStock }] });

let handlers: Record<string, (args: any) => unknown>;
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, any>);
const notify = vi.fn();
const go = vi.fn<(route: Route) => void>();
const props = (codes = ALL) => ({ access: accessOf({ isOwner: codes === ALL, inCharge: codes === ALL, any: codes, businessWide: codes, currency: "TZS", today: "2026-12-29", roles: [] }), notify, go });

beforeEach(() => {
  handlers = {
    list_locations: () => [{ id: "w-1", branchId: "b-1", branchName: "Main", kind: "warehouse", name: "Store", address: "", notes: "", isActive: true, version: 1, stockedProducts: 1 }],
    product_options: () => [product], list_customers: () => ({ items: [juma], hasMore: false }), get_customer: () => juma, list_branches: () => [{ id: "b-1", code: "MAIN", name: "Main", isActive: true }],
    quote_sale: () => quote("20,000"), get_sale: () => sale, post_sale: () => ({ ...sale, paymentState: "paid", outstanding: "0" }),
    customer_openings: () => [], customer_statement: () => ({ customer: juma, currency: "TZS", dateFrom: null, dateTo: null, openingBalance: "0", closingBalance: "19,500", entries: [{ kind: "sale", sourceId: "s-1", number: "MAIN-SAL-000001", businessDate: "2026-12-29", branchName: "Main", change: "20,000", balance: "20,000" }] }),
  };
  invokeMock.mockImplementation(async (command: string, args: unknown) => {
    const handler = handlers[command];
    if (!handler) throw new Error(`unexpected command ${command}`);
    return handler(args);
  });
});
afterEach(() => { cleanup(); invokeMock.mockReset(); notify.mockReset(); go.mockReset(); });

const type = async (label: string, value: string) => fireEvent.change(await screen.findByLabelText(label), { target: { value } });
const click = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
const fillCart = async () => { await type("Product, line 1", "S-1"); await type("Quantity, line 1", "20"); await waitFor(() => expect(screen.getAllByText("TZS 20,000").length).toBeGreaterThan(0)); };

describe("new sale", () => {
  it("sells to a walk-in customer for the total the backend quoted", async () => {
    render(<SalesModule {...props()} tab="new" />);
    await fillCart();
    expect(screen.getByRole<HTMLButtonElement>("radio", { name: "On credit" }).disabled).toBe(true);
    await click("Complete sale");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-SAL-000001 completed."));
    expect(calls("post_sale")[0]).toEqual({ requestId: expect.stringMatching(/^[0-9a-f]{32}$/), input: {
      draft: null, expectedTotal: "20,000", useCredit: null, payment: { amount: "20,000", tender: { method: "cash", reference: null, allowRepeatedReference: false } },
      sale: { locationId: "w-1", customerId: null, note: null, lines: [{ productUnitId: "pu-1", quantity: "20", unitPrice: null, discount: null }] },
    } });
    expect(await screen.findByRole("heading", { name: "MAIN-SAL-000001" })).toBeTruthy();
  });

  it("counts what a scanner reads, one pack at a time", async () => {
    handlers.product_options = () => [{ ...product, units: [unit, crate] }];
    render(<SalesModule {...props()} tab="new" />);
    const box = await screen.findByLabelText("Scan barcode");
    const scan = (code: string) => { fireEvent.change(box, { target: { value: code } }); fireEvent.keyDown(box, { key: "Enter" }); };
    scan("600100"); scan("600100"); scan("600124");
    expect(await screen.findByText("Soda, 1 Crate added.")).toBeTruthy();
    expect(screen.getByLabelText<HTMLInputElement>("Quantity, line 1").value).toBe("2");
    expect(screen.getByLabelText<HTMLInputElement>("Product, line 2").value).toBe("S-1 · Soda");
    await waitFor(() => expect(calls("quote_sale").at(-1)?.input.lines).toEqual([{ productUnitId: "pu-1", quantity: "2", unitPrice: null, discount: null }, { productUnitId: "pu-2", quantity: "1", unitPrice: null, discount: null }]));
    scan("999");
    expect((await screen.findByRole("alert")).textContent).toContain("No product has the code 999.");
    expect(screen.queryByLabelText("Product, line 3")).toBeNull();
  });

  it("sells on credit to a chosen customer", async () => {
    render(<SalesModule {...props()} tab="new" />);
    await fillCart();
    await type("Customer", "Juma · 0754");
    const credit = screen.getByRole<HTMLButtonElement>("radio", { name: "On credit" });
    await waitFor(() => expect(credit.disabled).toBe(false));
    fireEvent.click(credit);
    await click("Complete sale");
    await waitFor(() => expect(calls("post_sale")[0]?.input).toMatchObject({ payment: null, sale: { customerId: "c-1" } }));
  });

  it("will not complete a sale without enough stock or a current price", async () => {
    handlers.quote_sale = () => quote("20,000", false);
    render(<SalesModule {...props()} tab="new" />);
    await fillCart();
    expect(screen.getByText(/Not enough stock/)).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Complete sale" }).disabled).toBe(true);
    handlers.quote_sale = () => { throw { code: "invalid", message: "Soda has no price per Piece today.", field: "unitPrice" }; };
    await type("Quantity, line 1", "21");
    expect((await screen.findByRole("alert")).textContent).toMatch(/no price/);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Complete sale" }).disabled).toBe(true);
  });

  it("keeps the cart and the same request when completing fails", async () => {
    handlers.post_sale = () => { throw { code: "conflict", message: "Prices have changed. The total is now TZS 21,000.", field: null }; };
    render(<SalesModule {...props()} tab="new" />);
    await fillCart();
    await click("Complete sale");
    expect((await screen.findByRole("alert")).textContent).toMatch(/Prices have changed/);
    await click("Complete sale");
    await waitFor(() => expect(calls("post_sale")).toHaveLength(2));
    expect(calls("post_sale")[0]?.requestId).toBe(calls("post_sale")[1]?.requestId);
    expect(screen.getByLabelText<HTMLInputElement>("Quantity, line 1").value).toBe("20");
  });

  it("lets a seller prepare but not price or take cash", async () => {
    handlers.save_sale_draft = () => ({ ...sale, status: "draft", number: null, paymentState: null });
    render(<SalesModule {...props(["product.view", "sale.view", "sale.create", "sale.post", "customer.view"])} tab="new" />);
    await fillCart();
    expect(screen.getByLabelText<HTMLInputElement>("Price each, line 1").disabled).toBe(true);
    expect(screen.queryByLabelText("Discount, line 1")).toBeNull();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Complete sale" }).disabled).toBe(true);
    await click("Save as draft");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("Draft saved. It does not hold any stock."));
  });
});

describe("a completed sale", () => {
  const open = async () => { render(<SalesModule {...props()} tab="history" id="s-1" />); await screen.findByRole("heading", { name: "MAIN-SAL-000001" }); };

  it("asks before accepting a repeated payment reference", async () => {
    handlers.record_payment = ({ input }) => { if (!input.tender.allowRepeatedReference) throw { code: "conflict", message: "Reference QX1 is already recorded on MAIN-PAY-000001. Confirm that this is a different payment.", field: null }; return { number: "MAIN-PAY-000002" }; };
    await open();
    await click("Receive payment");
    await type("Method", "mobile_money");
    await type("Transaction reference", "QX1");
    await click("Record payment");
    fireEvent.click(await screen.findByLabelText("This is a different payment with the same reference"));
    await click("Record payment");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-PAY-000002 recorded."));
    expect(calls("record_payment")[1]?.input).toMatchObject({ customerId: "c-1", branchId: "b-1", amount: "20,000", allocations: [{ saleId: "s-1", amount: "20,000" }] });
  });

  it("previews a return and sends good and damaged items apart", async () => {
    handlers.preview_return = () => ({ currency: "TZS", total: "3,000", reducesDebt: "1,000", refundable: "2,000", mustRefund: false });
    handlers.post_return = () => ({ id: "r-1", number: "MAIN-RTN-000001", total: "3,000", refund: null });
    await open();
    await click("Record return");
    await type("Good Soda", "2");
    await type("Damaged Soda", "1");
    await type("Reason", "Too many");
    fireEvent.click(await screen.findByRole("radio", { name: "Keep as customer credit" }));
    await waitFor(() => expect(screen.getAllByRole<HTMLButtonElement>("button", { name: "Record return" }).at(-1)?.disabled).toBe(false));
    fireEvent.click(screen.getAllByRole("button", { name: "Record return" }).at(-1)!);
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-RTN-000001 recorded."));
    expect(calls("post_return")[0]?.input).toEqual({ saleId: "s-1", reason: "Too many", refund: null, lines: [
      { saleLineId: "l-1", quantity: "2", inBaseUnits: true, disposition: "restock", note: null }, { saleLineId: "l-1", quantity: "1", inBaseUnits: true, disposition: "damaged", note: null },
    ] });
  });
});

describe("receipt", () => {
  it("prints a narrow slip that says what it is", async () => {
    const printed = vi.spyOn(window, "print").mockImplementation(() => { expect(document.body.classList.contains("printing-receipt")).toBe(true); });
    vi.stubGlobal("CSSStyleSheet", class { replaceSync(text: string) { expect(text).toContain("size: 58mm"); } });
    Object.defineProperty(document, "adoptedStyleSheets", { value: [], writable: true, configurable: true });
    render(<SalesModule {...props()} tab="history" id="s-1" />);
    await click("Receipt");
    const dialog = within(await screen.findByRole("dialog", { name: "Print receipt" }));
    expect(dialog.getByText("Internal record. Not a fiscal receipt or a tax invoice.")).toBeTruthy();
    fireEvent.click(dialog.getByRole("radio", { name: "58 mm paper" }));
    fireEvent.click(dialog.getByRole("button", { name: "Print" }));
    expect(printed).toHaveBeenCalledOnce();
    await waitFor(() => expect(document.body.classList.contains("printing-receipt")).toBe(false));
    vi.unstubAllGlobals();
  });
});

describe("customers", () => {
  it("records what was owed from before, and removes a mistake with a reason", async () => {
    const opening = { id: "o-1", number: "MAIN-OWE-000001", branchId: "b-1", branchName: "Main", owedSince: "2026-03-01", amount: "120,000", outstanding: "120,000", note: "Old book", createdByName: "Owner", removedReason: null, canRemove: true };
    handlers.record_customer_opening = () => opening;
    handlers.remove_customer_opening = () => opening;
    render(<CustomersScreen {...props()} id="c-1" />);
    await click("Add opening debt");
    await type("Amount owed (TZS)", "120,000");
    await type("Owed since", "2026-03-01");
    handlers.customer_openings = () => [opening];
    await click("Record debt");
    await waitFor(() => expect(notify).toHaveBeenCalledWith("MAIN-OWE-000001 recorded."));
    expect(calls("record_customer_opening")[0]).toEqual({ requestId: expect.stringMatching(/^[0-9a-f]{32}$/), input: { customerId: "c-1", branchId: "b-1", amount: "120,000", owedSince: "2026-03-01", note: null } });
    await click("Remove");
    await type("Reason", "Wrong customer");
    await click("Remove debt");
    await waitFor(() => expect(calls("remove_customer_opening")).toEqual([{ id: "o-1", reason: "Wrong customer" }]));
  });

  it("shows the statement and opens the sale behind it", async () => {
    render(<CustomersScreen {...props()} id="c-1" />);
    expect(await screen.findByText("+20,000")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "MAIN-SAL-000001" }));
    expect(go).toHaveBeenCalledWith({ page: "sales", tab: "history", id: "s-1" });
  });

  it("sets credit terms with the version it was opened at", async () => {
    handlers.configure_customer_credit = () => juma;
    render(<CustomersScreen {...props()} id="c-1" />);
    await click("Credit terms");
    await type("Most they may owe (TZS)", "50,000");
    await click("Save terms");
    await waitFor(() => expect(calls("configure_customer_credit")[0]).toEqual({ id: "c-1", version: 3, allowed: true, limit: "50,000" }));
  });

  it("offers staff only what their role allows", async () => {
    render(<CustomersScreen {...props(["customer.view"])} id="c-1" />);
    await screen.findByRole("heading", { name: "Juma" });
    expect(screen.queryByRole("button", { name: /Receive payment|Refund credit|Credit terms|Edit|Deactivate/ })).toBeNull();
    expect(within(screen.getByRole("table")).getAllByRole("row")).toHaveLength(2);
  });
});
