import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { accessOf, type ScreenProps } from "../access";
import { AccountsScreen } from "./AccountsScreen";
import { ExpensesScreen } from "./ExpensesScreen";

type Args = Record<string, unknown>;
const handlers: Record<string, (args: Args) => unknown> = {};
const invoke = vi.fn(async (command: string, args: Args) => {
  if (!handlers[command]) throw { code: "missing", message: `no handler for ${command}` };
  return handlers[command](args ?? {});
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: Args) => invoke(command, args) }));

const me = { currency: "TZS", today: "2027-01-01", hasStaff: true, roles: [] as string[] };
const ALL = ["expense.view", "expense.create", "expense.approve", "cash.view"];
/** `wide`: what someone may do in the whole business, and not only in one branch. */
const as = (isOwner: boolean, any: string[], wide = any) => ({ access: accessOf({ ...me, isOwner, inCharge: isOwner, any, businessWide: wide } as never), notify: vi.fn(), go: vi.fn(), route: {} }) as unknown as ScreenProps;
const account = (id: string, kind: string, name: string, balance: string) => ({ id, name, kind, branchId: "b-1", branchName: "Main", isDefault: true, isActive: true, version: 1, balance, hasOpening: true, openShift: null, countPending: false });
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  invoke.mockClear();
  for (const key of Object.keys(handlers)) delete handlers[key];
  Object.assign(handlers, {
    list_money_accounts: () => [account("a-1", "cash", "Cash", "5,000")],
    list_money_records: () => ({ items: [], hasMore: false }),
    list_expense_categories: () => [{ id: "k-1", name: "Rent", isActive: true, version: 1 }, { id: "k-2", name: "Water", isActive: false, version: 2 }],
    record_money: () => ({ id: "m-1", number: "EXP-1", status: "posted", currency: "TZS", amount: "1,000" }),
  });
});
afterEach(cleanup);

describe("expenses", () => {
  const options = async () => [...(await screen.findByLabelText("What was it for?") as HTMLSelectElement).options].map((option) => option.text);

  it("offers the kinds in use, and lets the owner write another one in the same form", async () => {
    handlers.save_expense_category = ({ name }) => [{ id: "k-1", name: "Rent", isActive: true, version: 1 }, { id: "k-9", name, isActive: true, version: 1 }];
    render(<ExpensesScreen {...as(true, ALL)} />);
    fireEvent.click(await screen.findByRole("button", { name: "＋ Record expense" }));
    expect(await options()).toEqual(["Choose", "Rent", "Something else…"]);
    fireEvent.change(screen.getByLabelText("What was it for?"), { target: { value: "another" } });
    fireEvent.change(screen.getByLabelText("Name of the new kind"), { target: { value: " Shop  paint " } });
    fireEvent.change(screen.getByLabelText("Amount (TZS)"), { target: { value: "1000" } });
    fireEvent.click(screen.getByRole("button", { name: "Record" }));
    await waitFor(() => expect(calls("record_money")).toHaveLength(1));
    expect(calls("save_expense_category")).toEqual([{ category: null, name: "Shop paint", active: true }]);
    expect(calls("record_money")[0]).toMatchObject({ input: { docType: "expense", categoryId: "k-9", amount: "1000" } });
  });

  it("offers a branch manager only what the business already has", async () => {
    render(<ExpensesScreen {...as(false, ALL, [])} />);
    fireEvent.click(await screen.findByRole("button", { name: "＋ Record expense" }));
    expect(await options()).toEqual(["Choose", "Rent"]);
    expect(screen.queryByRole("button", { name: "Kinds of expense" })).toBeNull();
  });
});

describe("money accounts", () => {
  beforeEach(() => {
    handlers.cash_position = () => ({ dateFrom: me.today, dateTo: me.today, currency: "TZS", generatedAt: "", accounts: [], opening: "0", closing: "0", pendingExpenses: "0" });
    handlers.list_branches = () => [{ id: "b-1", code: "MAIN", name: "Main", isActive: true }, { id: "b-2", code: "ARU", name: "Arusha", isActive: true }];
    const row = (branchId: string, name: string, isHere: boolean, cash: string) => ({ branchId, name, isHere, sales: 1, sold: "0", returned: "0", net: "0", cash, bank: "0", mobileMoney: "700", lastSaleAt: null, lastSeenAt: new Date().toISOString() });
    handlers.all_branches = () => ({ currency: "TZS", branches: [row("b-1", "Main", true, "5,000"), row("b-2", "Arusha", false, "3,000")], total: row("", "", false, "8,000") });
  });

  it("shows the owner what the other branches hold", async () => {
    handlers.sync_status = () => ({ state: "synced", joined: false, branchId: "b-1" });
    render(<AccountsScreen {...as(true, ALL)} />);
    const line = (await screen.findByText("Arusha")).closest("tr")!;
    expect(within(line).getByText("3,000")).toBeTruthy();
    expect(screen.queryByText("8,000")).toBeNull();
  });

  it("asks the service for nothing when the business has no other branches or is not connected", async () => {
    handlers.sync_status = () => ({ state: "local_only", joined: false, branchId: null });
    render(<AccountsScreen {...as(true, ALL)} />);
    expect(await screen.findByText("TZS 5,000")).toBeTruthy();
    expect(screen.queryByText("Money in your other branches")).toBeNull();
    expect(calls("all_branches")).toHaveLength(0);
  });
});
