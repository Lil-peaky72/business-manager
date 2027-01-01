const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { StartupReport } from "./commands";
import { pages } from "./navigation";

const started = (): StartupReport => ({
  outcome: "started",
  appVersion: "0.1.0",
  database: { schemaVersion: 1 },
  config: { language: "en" },
});

const figure = (value: string, changePercent: string | null) => ({ value, changePercent, trend: Array.from({ length: 30 }, (_, day) => day) });
const codes = ["sale.view", "product.view", "stock.view", "customer.view", "employee.view", "employee.create", "role.view", "role.manage", "audit.view", "product.create", "warehouse.view", "supplier.view", "cash.view"];
let answers: Record<string, unknown>;

beforeEach(() => {
  answers = {
    business_registered: true, logout: null,
    current_session: { userId: "owner-1", displayName: "Derick Mwesiga", isOwner: true, inCharge: true, mustChangePassword: false },
    update_state: { current: "0.3.0", found: null, stage: "idle", percent: null },
    support_contact: { email: null, phone: null, vendorIsTold: false },
    licence_notice: { closed: false, closesOn: null, daysLeft: null, show: false, trial: false, message: null, contact: null, needsInternet: false, connectBy: null, connectDaysLeft: null },
    my_permissions: { isOwner: true, inCharge: true, any: codes, businessWide: codes, currency: "TZS", today: "2026-12-07", roles: ["Owner"] },
    business_details: { name: "Test Wholesale", currency: "TZS", timeZone: "Africa/Dar_es_Salaam", locale: "en-TZ", taxNumber: "", address: "Arusha", phone: "", email: "", isActive: true, costingMethod: "moving_average" },
    dashboard: { today: "2026-12-07", currency: "TZS", salesThisMonth: figure("8,450,000", "12.5"), productsInStock: figure("2,340", "-3.2"), team: figure("3", null), roles: [{ role: "Owner", count: 1 }, { role: "Driver", count: 1 }, { role: "Seller", count: 1 }], staffRoles: 4, staffRolesWithPermissions: 4 },
    system_health: { percent: "100", checkedAt: "2026-12-07T08:00:00Z", checks: ["database_file", "linked_records", "stock_ledger", "customer_balances", "audit_history"].map((code) => ({ code, ok: true })) },
    list_notices: [], list_alerts: [{ kind: "transfers_in_transit", count: 2 }], search_everything: [],
    search_audit: { events: [{ id: "e1", occurredAt: "2026-12-07T06:00:00Z", localTime: "2026-12-07 09:00", action: "employee.created", category: "employees", actorUserId: "owner-1", actorName: "Derick Mwesiga", entityType: "employee", entityId: "x", entityLabel: "Amina Juma", branchName: "Main", reason: null, before: null, after: { job_title: "Seller" }, hashHex: "00" }], hasMore: false },
    audit_actors: [], list_employees: [], list_permissions: [], role_permissions: [], list_locations: [], product_options: [], list_categories: [], list_units: [], list_branches: [], list_transfers: [], list_money_accounts: [], list_expense_categories: [], available_reports: [],
    list_purchase_orders: { items: [], hasMore: false }, cash_position: { dateFrom: "2026-12-07", dateTo: "2026-12-07", currency: "TZS", generatedAt: "", opening: "0", closing: "0", pendingExpenses: "0", accounts: [] },
    list_roles: [{ id: "owner-role", name: "Owner", isSystem: true }, { id: "seller-role", name: "Seller", isSystem: false }],
    list_products: { items: [], hasMore: false }, list_balances: { items: [], hasMore: false }, list_customers: { items: [], hasMore: false }, list_sales: { items: [], hasMore: false },
    sales_report: { dateFrom: "2026-12-01", dateTo: "2026-12-07", currency: "TZS", generatedAt: "", sales: 0, sold: "0", discounts: "0", returned: "0", net: "0", received: "0", refunded: "0", stillOwed: "0", days: [], products: [], methods: [] },
  };
  invokeMock.mockImplementation((command: string) => (command in answers ? Promise.resolve(answers[command]) : Promise.reject(new Error(`unexpected command ${command}`))));
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("startup", () => {
  it("shows a loading state until the native side answers", () => {
    render(<App start={() => new Promise(() => {})} />);
    expect(screen.getByRole("status").textContent).toMatch(/Starting/);
  });

  it("opens the shell when the database is ready", async () => {
    render(<App start={async () => started()} />);
    expect(await screen.findByText("Welcome back, Derick!")).toBeTruthy();
  });

  it("explains a failure and retries", async () => {
    const start = vi
      .fn<() => Promise<StartupReport>>()
      .mockResolvedValueOnce({ outcome: "failed", step: "database_initialize", code: "locked" })
      .mockResolvedValueOnce(started());
    render(<App start={start} />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/Another program.*Opening the local database.*locked/);
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Welcome back, Derick!")).toBeTruthy();
    expect(start).toHaveBeenCalledTimes(2);
  });

  it("gives safe guidance when an encrypted database cannot be opened", async () => {
    render(<App start={async () => ({
      outcome: "failed",
      step: "database_initialize",
      code: "open_failed",
    })} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/may be damaged or may not match its protected key/);
    expect(alert.textContent).toMatch(/Do not delete or replace either file/);
    expect(alert.textContent).not.toMatch(/free space/);
  });

  it("reports an unreachable native service", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(<App start={() => Promise.reject(new Error("no bridge"))} />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/did not respond/);
  });

  it("starts without calling the network", async () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    render(<App start={async () => started()} />);
    await screen.findByRole("navigation");
    expect(fetch).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});

const names = ["Dashboard", "Sales & Products", "Inventory", "Purchasing", "Customers", "Cash & Expenses", "Employees", "Roles & Permissions", "Audit History", "Business Settings", "Reports", "Help & Support"];

describe("navigation", () => {
  it("lists the approved pages in order and opens each", async () => {
    render(<App start={async () => started()} />);
    const navigation = await screen.findByRole("navigation");
    expect(within(navigation).getAllByRole("button").map((button) => button.textContent)).toEqual(names);
    expect(pages.map((page) => page.name)).toEqual(names);
    for (const name of names) {
      fireEvent.click(within(navigation).getByRole("button", { name }));
      expect(within(navigation).getByRole("button", { name }).getAttribute("aria-current")).toBe("page");
      expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(name);
      await waitFor(() => expect(screen.queryByText("Loading…")).toBeNull());
      expect(screen.queryByRole("alert")).toBeNull();
    }
  });

  it("hides pages the role does not include", async () => {
    answers.my_permissions = { isOwner: false, any: ["product.view"], businessWide: ["product.view"], currency: "TZS", today: "2026-12-07", roles: ["Seller"] };
    render(<App start={async () => started()} />);
    const navigation = await screen.findByRole("navigation");
    expect(within(navigation).getAllByRole("button").map((button) => button.textContent)).toEqual(["Dashboard", "Sales & Products", "Business Settings", "Help & Support"]);
  });
});

describe("dashboard", () => {
  const open = async () => { render(<App start={async () => started()} />); await screen.findByText("TZS 8,450,000"); };

  it("shows only what the backend reports", async () => {
    await open();
    expect(screen.getByText("Business Active • 7 Dec 2026")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Total Sales.*12.5%.*higher than the same days last month/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Products in Stock.*3.2%.*lower than 30 days ago/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Total Employees.*No earlier figure/ })).toBeTruthy();
    expect(await screen.findByText("New employee added: Amina Juma")).toBeTruthy();
    expect(screen.getByText("Role: Seller")).toBeTruthy();
    // Known positions come first, then the business's own.
    expect(screen.getByRole("img", { name: "Owner: 1, Seller: 1, Driver: 1" })).toBeTruthy();
    const profile = within(screen.getByRole("region", { name: "Business Profile" }));
    expect(profile.getByText("Location: Arusha")).toBeTruthy();
    expect(profile.getAllByText("Not added")).toHaveLength(3);
    expect(await screen.findByText("All systems secure")).toBeTruthy();
  });

  it("does not call a damaged database healthy", async () => {
    answers.system_health = { percent: "80", checkedAt: "2026-12-07T08:00:00Z", checks: [{ code: "database_file", ok: true }, { code: "audit_history", ok: false }] };
    await open();
    expect(await screen.findByText("80%")).toBeTruthy();
    expect(screen.queryByText("All systems secure")).toBeNull();
    expect(screen.queryByText("Your business is running smoothly.")).toBeNull();
    expect(screen.getByText("Audit history was altered")).toBeTruthy();
  });

  it("leaves out figures the role may not see", async () => {
    answers.dashboard = { ...(answers.dashboard as object), salesThisMonth: null, team: null, roles: [] };
    render(<App start={async () => started()} />);
    await screen.findByText("Products in Stock");
    expect(screen.queryByText("Total Sales (This Month)")).toBeNull();
    expect(screen.queryByText("Employee Overview")).toBeNull();
  });

  it("opens the page and form behind each quick action", async () => {
    await open();
    const quick = within(screen.getByRole("region", { name: "Quick Actions" })).getAllByRole("button");
    expect(quick.map((button) => button.textContent)).toEqual(["Add Employee", "Manage Roles", "Set Permissions", "Add Product", "View Reports", "Business Settings"]);
    fireEvent.click(screen.getByRole("button", { name: "Add Employee" }));
    expect(await screen.findByRole("heading", { name: "New employee" })).toBeTruthy();
    fireEvent.click(within(screen.getByRole("navigation")).getByRole("button", { name: "Dashboard" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add Product" }));
    expect(await screen.findByRole("heading", { name: "New product" })).toBeTruthy();
  });
});

describe("top bar", () => {
  it("searches the backend and opens the chosen record", async () => {
    answers.search_everything = [{ kind: "employee", id: "e-1", title: "Amina Juma", detail: "EMP-1 · Seller" }];
    answers.list_employees = [{ id: "e-1", employee_number: "EMP-1", full_name: "Amina Juma", phone: null, email: null, job_title: "Seller", home_branch_id: null, linked_user_id: null, status: "active" }, { id: "e-2", employee_number: "EMP-2", full_name: "Peter Mushi", phone: null, email: null, job_title: null, home_branch_id: null, linked_user_id: null, status: "active" }];
    render(<App start={async () => started()} />);
    const box = await screen.findByRole("searchbox", { name: "Search anything" });
    fireEvent.change(box, { target: { value: "a" } });
    expect(screen.getByText("Type at least two letters.")).toBeTruthy();
    fireEvent.change(box, { target: { value: "amina" } });
    fireEvent.click(await screen.findByRole("button", { name: /Amina Juma.*Employee/ }));
    expect(invokeMock).toHaveBeenCalledWith("search_everything", { query: "amina" });
    expect(await screen.findByText("EMP-1")).toBeTruthy();
    expect(screen.queryByText("Peter Mushi")).toBeNull();
  });

  it("counts what needs attention and leads to it", async () => {
    render(<App start={async () => started()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Notifications, 1 need attention" }));
    fireEvent.click(await screen.findByRole("button", { name: "2 transfers have not arrived yet" }));
    expect((await screen.findByRole("tab", { name: "Transfers" })).getAttribute("aria-selected")).toBe("true");
  });

  it("signs out", async () => {
    render(<App start={async () => started()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Your account" }));
    fireEvent.click(screen.getByRole("button", { name: "Sign out" }));
    expect(await screen.findByRole("button", { name: "Sign in" })).toBeTruthy();
    expect(invokeMock).toHaveBeenCalledWith("logout");
  });
});
