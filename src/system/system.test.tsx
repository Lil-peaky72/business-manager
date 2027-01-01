const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { accessOf } from "../access";
import { EmployeesScreen } from "../admin/EmployeesScreen";
import { MoneyModule } from "../money/MoneyModule";
import { InvoicesScreen } from "../purchasing/InvoicesScreen";
import { ReportsModule } from "../reports/ReportsModule";
import { NoticeBoard } from "../NoticeBoard";
import { Shell } from "../Shell";
import { LoginScreen, SetupScreen } from "../auth/AuthScreens";
import { readInvitation } from "./invitation";
import { BackupPanel } from "./BackupPanel";
import { ComputersPanel } from "./ComputersPanel";
import pkg from "../../package.json";
import notes from "../../release-notes.json";
import app from "../../src-tauri/tauri.conf.json";

type Handler = (args: Record<string, unknown>) => unknown;
let handlers: Record<string, Handler>;
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const owner = { userId: "u-1", displayName: "Derick Mwesiga", isOwner: true, inCharge: true, mustChangePassword: false };
const quiet = { closed: false, closesOn: null, daysLeft: null, show: false, trial: false, message: null, contact: null, needsInternet: false, connectBy: null, connectDaysLeft: null };
const me = { isOwner: true, inCharge: true, any: [] as string[], businessWide: [] as string[], currency: "TZS", today: "2026-12-30", roles: [] as string[] };
const upToDate = { current: "0.3.0", found: null as null | { version: string; notes: string; notesSw: string | null }, stage: "idle", percent: null as number | null };
const allow = (codes: string[], isOwner = false, inCharge = isOwner) => ({ access: accessOf({ ...me, isOwner, inCharge, any: codes, businessWide: codes }), notify: vi.fn(), go: vi.fn() });
const type = (label: string | RegExp, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

const heard = new Date(Date.now() - 3 * 3_600_000).toISOString();
const connected = { state: "synced", joined: false, branchId: "b-1" as string | null, serverUrl: "https://abcdefghijklmnopqrst.supabase.co/functions/v1/bm", waiting: 0, setAside: 0, conflicts: 0, lastSuccessAt: heard, lastError: null };
const alone = { ...connected, state: "local_only", branchId: null, serverUrl: null };
const newCode = `BM1-${"a1".repeat(16)}-${"0f".repeat(8)}`;
const personCode = `BM2-${"b2".repeat(16)}-${"0f".repeat(8)}`;

beforeEach(() => {
  handlers = {
    business_registered: () => true, current_session: () => owner, logout: () => null, licence_notice: () => quiet, licence_notice_seen: () => null, my_permissions: () => me,
    support_contact: () => ({ email: "vendor@example.com", phone: "+255700000000", vendorIsTold: true }), open_support: () => null, update_state: () => upToDate,
    business_details: () => ({ name: "Test Traders", currency: "TZS", timeZone: "Africa/Dar_es_Salaam", locale: "en-TZ", taxNumber: "", address: "", phone: "", email: "", isActive: true, costingMethod: "fifo" }),
    dashboard: () => ({ today: "2026-12-30", currency: "TZS", salesThisMonth: null, productsInStock: null, team: null, roles: [], staffRoles: 1, staffRolesWithPermissions: 1 }),
    system_health: () => ({ percent: "100", checkedAt: "2026-12-30T00:00:00Z", checks: [] }), list_alerts: () => [], list_notices: () => [],
    list_branches: () => [{ id: "b-1", code: "MAIN", name: "Main", isActive: true }],
  };
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => { const handler = handlers[command]; if (!handler) throw new Error(`unexpected command ${command}`); return handler(args); });
});
afterEach(() => { cleanup(); vi.useRealTimers(); });

describe("notice board", () => {
  const notice = { id: "n-1", text: "We close at 4 on Friday.", audience: "business", audienceName: null as string | null, forMe: false, postedBy: "Derick Mwesiga", postedAt: new Date().toISOString(), shownUntil: null, mayRemove: true };

  it("lets the owner write to the business, a branch or one employee, and take it down", async () => {
    let board: object[] = [];
    handlers.list_notices = () => board;
    handlers.notice_audiences = () => ({ wholeBusiness: true, branches: [{ id: "b-1", name: "Main" }, { id: "b-2", name: "Arusha" }], employees: [{ id: "e-1", name: "Asha Ali" }] });
    handlers.post_notice = ({ input }) => { board = [{ ...notice, ...(input as object), audience: "employee", audienceName: "Asha Ali" }]; return board; };
    handlers.remove_notice = () => { board = []; return board; };
    const { access, notify } = allow(["notice.post"], true);
    render(<NoticeBoard access={access} notify={notify} />);
    expect(await screen.findByText("No notices now.")).toBeTruthy();
    press("＋ Write a notice");
    fireEvent.change(await screen.findByLabelText("Notice"), { target: { value: "Call me." } });
    expect([...(screen.getByLabelText("Who should see it?") as HTMLSelectElement).options].map((option) => option.text)).toEqual(["The whole business", "Main", "Arusha", "Asha Ali"]);
    type("Who should see it?", "employee:e-1");
    press("Post notice");
    expect(await screen.findByText("Call me.")).toBeTruthy();
    expect(screen.getByText("For Asha Ali")).toBeTruthy();
    expect(calls("post_notice")[0]).toMatchObject({ input: { text: "Call me.", branchId: null, employeeId: "e-1", shownUntil: null } });
    press("Take down");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Take down" }));
    expect(await screen.findByText("No notices now.")).toBeTruthy();
    expect(calls("remove_notice")).toEqual([{ id: "n-1" }]);
  });

  it("shows an employee what is meant for them, with nothing to write or take down", async () => {
    handlers.list_notices = () => [{ ...notice, id: "n-2", text: "Well done, Asha.", audience: "employee", audienceName: "Asha Ali", forMe: true, mayRemove: false }, { ...notice, mayRemove: false }];
    const { access, notify } = allow(["sale.create"]);
    render(<NoticeBoard access={access} notify={notify} />);
    expect(await screen.findByText("For you")).toBeTruthy();
    expect(screen.getByText("For the whole business")).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("signing in", () => {
  it("makes staff replace a temporary password before anything else", async () => {
    let session = { ...owner, displayName: "Asha Ali", isOwner: false, mustChangePassword: true };
    handlers.current_session = () => session;
    handlers.change_password = () => { session = { ...session, mustChangePassword: false }; return session; };
    render(<Shell appVersion="1" />);
    expect(await screen.findByText("Welcome, Asha")).toBeTruthy();
    expect(screen.queryByRole("navigation")).toBeNull();
    type("Temporary password", "temporary pass 1");
    type("New password", "my own long words");
    type("Type it again", "my own long word");
    expect((screen.getByLabelText("Type it again") as HTMLInputElement).validationMessage).toMatch(/not the same/);
    type("Type it again", "my own long words");
    press("Save and continue");
    expect(await screen.findByText("Welcome back, Asha!")).toBeTruthy();
    expect(calls("change_password")[0]).toEqual({ current: "temporary pass 1", newPassword: "my own long words" });
  });

  it("says why a sign-in failed", async () => {
    handlers.current_session = () => { throw { code: "not_authenticated" }; };
    let answer: unknown = { code: "invalid_credentials" };
    handlers.login = () => { throw answer; };
    render(<Shell appVersion="1" />);
    type(await screen.findByLabelText("Username").then(() => "Username"), "owner");
    type("Password", "x");
    press("Sign in");
    expect(await screen.findByText("Username or password is incorrect.")).toBeTruthy();
    answer = { code: "locked_out", detail: { retry_after_seconds: 120 } };
    press("Sign in");
    expect(await screen.findByText("Too many wrong attempts. Try again in 2 minutes.")).toBeTruthy();
  });

  it("locks when Rust ended the session, and keeps the screen for the same person", async () => {
    handlers.login = () => owner;
    render(<Shell appVersion="1" />);
    fireEvent.click(await screen.findByRole("button", { name: "Business Settings" }));
    type("Business name", "Half typed");
    handlers.update_business_details = () => { throw { code: "not_authenticated", message: "Sign in again to continue.", field: null }; };
    press("Save profile");
    expect(await screen.findByText("Signed out for safety")).toBeTruthy();
    // The hourly look at the licence fails while locked, and must not discard the page behind.
    handlers.licence_notice = () => { throw { code: "not_authenticated", message: "Sign in again to continue.", field: null }; };
    window.dispatchEvent(new Event("licence-changed"));
    await waitFor(() => expect(calls("licence_notice").length).toBeGreaterThan(1));
    type("Username", "owner");
    type("Password", "secret");
    press("Sign in");
    await waitFor(() => expect(screen.queryByText("Signed out for safety")).toBeNull());
    expect((screen.getByLabelText("Business name") as HTMLInputElement).value).toBe("Half typed");
  });

  it("puts an open window aside while the screen is locked, and brings it back", async () => {
    render(<Shell appVersion="1" />);
    fireEvent.click(await screen.findByRole("button", { name: "Your account" }));
    press("Change password");
    const open = () => (document.querySelector("dialog.confirm-dialog") as HTMLDialogElement).open;
    type("Current password", "half typed");
    expect(open()).toBe(true);
    window.dispatchEvent(new Event("signed-out"));
    await screen.findByLabelText("Username");
    expect(open()).toBe(false);
    handlers.login = () => owner;
    type("Username", "owner");
    type("Password", "correct horse battery");
    press("Sign in");
    await waitFor(() => expect(open()).toBe(true));
    expect((screen.getByLabelText("Current password") as HTMLInputElement).value).toBe("half typed");
  });

  it("offers three ways to start on a new computer", async () => {
    handlers.business_registered = () => false;
    render(<Shell appVersion="1" />);
    expect(await screen.findByRole("button", { name: /Start a new business/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Join my business/ })).toBeTruthy();
    press(/Restore a backup/);
    expect(screen.getByLabelText("Backup file")).toBeTruthy();
  });

  it("tells a new customer what the vendor hears, and offers both languages", async () => {
    handlers.business_registered = () => false;
    render(<Shell appVersion="1" />);
    fireEvent.click(await screen.findByRole("button", { name: /Start a new business/ }));
    expect(await screen.findByText(/tells its vendor your business name, this computer's number and the version/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "English" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Kiswahili" }).getAttribute("aria-pressed")).toBe("false");
  });
});

describe("language", () => {
  it("is changed from the person's own menu", async () => {
    render(<Shell appVersion="1" />);
    fireEvent.click(await screen.findByRole("button", { name: "Your account" }));
    fireEvent.click(screen.getByRole("button", { name: "Kiswahili" }));
    expect([localStorage.getItem("language"), localStorage.getItem("language.u-1")]).toEqual(["sw", "sw"]);
    localStorage.clear();
  });
});

describe("a new version", () => {
  const ready = { ...upToDate, found: { version: "0.4.0", notes: "Faster reports.", notesSw: "Ripoti za haraka." } };
  afterEach(() => localStorage.clear());

  it("is installed only when someone says so, and shows how far it is", async () => {
    let state = ready;
    let finish = (_: unknown) => {};
    handlers.update_state = () => state;
    handlers.install_update = () => { state = { ...ready, stage: "downloading", percent: 40 }; return new Promise((_, no) => { finish = no; }); };
    render(<Shell appVersion="0.3.0" />);
    expect(await screen.findByText("Version 0.4.0 of Business Manager is ready.")).toBeTruthy();
    expect(calls("install_update")).toHaveLength(0);
    press("Update now");
    const dialog = within(screen.getByRole("dialog", { name: "Version 0.4.0 is ready" }));
    expect(dialog.getByText("Faster reports.")).toBeTruthy();
    expect(dialog.getByText(/a copy of your records is kept/)).toBeTruthy();
    fireEvent.click(dialog.getByRole("button", { name: "Update now" }));
    expect(await dialog.findByText("Downloading… 40%")).toBeTruthy();
    expect((dialog.getByRole("button", { name: "Not now" }) as HTMLButtonElement).disabled).toBe(true);
    state = ready;
    finish({ code: "conflict", message: "The new version could not be downloaded. Check the internet and try again. Nothing was changed.", field: null });
    expect(await dialog.findByText(/could not be downloaded/)).toBeTruthy();
    expect((dialog.getByRole("button", { name: "Update now" }) as HTMLButtonElement).disabled).toBe(false);
  });
  it("waits until tomorrow after Later, and a newer one asks again", async () => {
    let state = ready;
    handlers.update_state = () => state;
    render(<Shell appVersion="0.3.0" />);
    fireEvent.click(await screen.findByRole("button", { name: "Later" }));
    expect(screen.queryByText(/is ready/)).toBeNull();
    cleanup();
    render(<Shell appVersion="0.3.0" />);
    await screen.findByText("Welcome back, Derick!");
    expect(screen.queryByText(/is ready/)).toBeNull();
    cleanup();
    state = { ...ready, found: { ...ready.found, version: "0.4.1" } };
    render(<Shell appVersion="0.3.0" />);
    expect(await screen.findByText(/Version 0.4.1/)).toBeTruthy();
  });
  it("is offered before signing in, and can be asked for under Help", async () => {
    handlers.update_state = () => ready;
    handlers.current_session = () => { throw { code: "not_authenticated" }; };
    render(<Shell appVersion="0.3.0" />);
    expect(await screen.findByLabelText("Username")).toBeTruthy();
    expect(await screen.findByText(/Version 0.4.0/)).toBeTruthy();
    cleanup();
    handlers.current_session = () => owner;
    handlers.update_state = () => upToDate;
    handlers.look_for_update = () => upToDate;
    render(<Shell appVersion="0.3.0" />);
    fireEvent.click(await screen.findByRole("button", { name: "Help & Support" }));
    fireEvent.click(screen.getByRole("button", { name: "Check now" }));
    expect(await screen.findByText("You have the newest version.")).toBeTruthy();
    handlers.update_state = () => ready;
    handlers.look_for_update = () => ready;
    fireEvent.click(screen.getByRole("button", { name: "Check now" }));
    expect(await screen.findByRole("dialog", { name: "Version 0.4.0 is ready" })).toBeTruthy();
  });
  it("has notes in both languages for the version that is built", () => {
    expect(notes.version).toBe(pkg.version);
    expect(app.version).toBe(pkg.version);
    expect(notes.en.length).toBeGreaterThan(0);
    expect(notes.sw).toHaveLength(notes.en.length);
  });
});

describe("licence", () => {
  const ending = { ...quiet, closesOn: "2027-01-13", daysLeft: 14, show: true, contact: "vendor@example.com" };
  it("reminds the owner once a day to download everything", async () => {
    let notice = ending;
    handlers.licence_notice = () => notice;
    handlers.licence_notice_seen = () => { notice = { ...ending, show: false }; return null; };
    handlers.choose_folder = () => "D:\\copy";
    handlers.export_all_records = () => ({ folder: "D:\\copy\\x", files: 40, rows: 1234 });
    render(<Shell appVersion="1" />);
    const dialog = within(await screen.findByRole("dialog", { name: "Your licence ends in 14 days" }));
    fireEvent.click(dialog.getByRole("button", { name: /Download my information/ }));
    expect(await dialog.findByText(/Open “All records” there in Excel/)).toBeTruthy();
    fireEvent.click(dialog.getByRole("button", { name: "Remind me tomorrow" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
  it("tells staff to speak to the owner, without the owner's buttons", async () => {
    handlers.licence_notice = () => ending;
    handlers.my_permissions = () => ({ ...me, isOwner: false, inCharge: false });
    render(<Shell appVersion="1" />);
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByText(/Tell the owner/)).toBeTruthy();
    expect(dialog.queryByRole("button", { name: /Download/ })).toBeNull();
  });
  it("closes everything but the way out when it has ended", async () => {
    handlers.licence_notice = () => ({ ...quiet, closed: true });
    handlers.licence_status = () => ({ state: "suspended", licenceId: "BM-1", edition: "Standard", modules: [], limits: { branches: 1, computers: 1, users: null }, usage: { branches: 1, computers: 1, users: 1 }, overLimit: [], endsOn: "2027-01-01", closesOn: "2027-01-01", closed: true, daysLeft: null, clockSetBack: false, canImport: true, trial: false, message: "Please call me.", contact: "vendor@example.com", canFetch: true, connectBy: null });
    handlers.backup_status = () => ({ codeConfirmedAt: null, settings: null, sameDrive: null, overdue: false, backups: [] });
    render(<Shell appVersion="1" />);
    expect(await screen.findByRole("heading", { name: "The licence has ended" })).toBeTruthy();
    expect(await screen.findByText("Please call me.")).toBeTruthy();
    expect(await screen.findByRole("button", { name: /Download my information/ })).toBeTruthy();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(calls("my_permissions")).toHaveLength(0);
  });
  it("says from the first day whom to contact when the trial ends", async () => {
    handlers.licence_notice = () => ({ ...ending, trial: true });
    render(<Shell appVersion="1" />);
    const dialog = within(await screen.findByRole("dialog", { name: "Your trial ends in 14 days" }));
    expect(dialog.getByText(/You can use everything until 13 Jan 2027/)).toBeTruthy();
    expect(await dialog.findByText("+255700000000")).toBeTruthy();
    expect(dialog.getByText("vendor@example.com")).toBeTruthy();
    fireEvent.click(dialog.getByRole("button", { name: "Open WhatsApp" }));
    await waitFor(() => expect(calls("open_support")[0]).toEqual({ by: "whatsApp", message: "Hello. I use Business Manager and I want to continue. Please approve my business." }));
  });
  it("sends the owner to help and support after the trial, and staff to the owner", async () => {
    handlers.licence_notice = () => ({ ...quiet, closed: true, trial: true });
    handlers.licence_status = () => ({ state: "none", licenceId: null, edition: null, modules: [], limits: { branches: null, computers: null, users: null }, usage: { branches: 1, computers: 1, users: 1 }, overLimit: [], endsOn: null, closesOn: "2026-12-29", closed: true, daysLeft: null, clockSetBack: false, canImport: true, trial: true, message: null, contact: "vendor@example.com", canFetch: true, connectBy: null });
    handlers.backup_status = () => ({ codeConfirmedAt: null, settings: null, sameDrive: null, overdue: false, backups: [] });
    render(<Shell appVersion="1" />);
    expect(await screen.findByRole("heading", { name: "Your trial has ended" })).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Write an email" }));
    await waitFor(() => expect(calls("open_support")[0]).toMatchObject({ by: "email" }));
    expect(screen.getByRole("button", { name: /Download my information/ })).toBeTruthy();
    cleanup();
    handlers.current_session = () => ({ ...owner, isOwner: false, inCharge: false });
    render(<Shell appVersion="1" />);
    expect(await screen.findByText(/Ask the owner to contact help and support/)).toBeTruthy();
    expect(await screen.findByText("+255700000000")).toBeTruthy();
  });
  it("asks for the internet before it closes, and only when that comes first", async () => {
    handlers.licence_notice = () => ({ ...ending, connectBy: "2027-01-04", connectDaysLeft: 5 });
    render(<Shell appVersion="1" />);
    const dialog = within(await screen.findByRole("dialog", { name: "Connect to the internet within 5 days" }));
    expect(dialog.getByText(/by 4 Jan 2027/)).toBeTruthy();
    cleanup();
    handlers.licence_notice = () => ({ ...ending, daysLeft: 3, connectBy: "2027-01-04", connectDaysLeft: 5 });
    render(<Shell appVersion="1" />);
    expect(await screen.findByRole("dialog", { name: "Your licence ends in 3 days" })).toBeTruthy();
  });
  it("opens again as soon as the computer was online", async () => {
    let closed = true;
    const status = { state: "needs_internet", licenceId: "BM-1", edition: "Standard", modules: [], limits: { branches: 1, computers: 1, users: null }, usage: { branches: 1, computers: 1, users: 1 }, overLimit: [], endsOn: "2027-12-31", closesOn: "2027-12-31", closed: true, daysLeft: 300, clockSetBack: false, canImport: true, trial: false, message: null, contact: null, canFetch: true, connectBy: "2027-01-04" };
    handlers.licence_notice = () => ({ ...quiet, closed, needsInternet: closed });
    handlers.licence_status = () => status;
    handlers.backup_status = () => ({ codeConfirmedAt: null, settings: null, sameDrive: null, overdue: false, backups: [] });
    handlers.fetch_licence = () => { closed = false; return { ...status, state: "valid", closed: false }; };
    render(<Shell appVersion="1" />);
    expect(await screen.findByRole("heading", { name: "Connect this computer to the internet" })).toBeTruthy();
    expect(screen.queryByText("The licence has ended")).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Check for my licence" }));
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Connect this computer to the internet" })).toBeNull());
    expect(await screen.findByRole("navigation")).toBeTruthy();
  });
});

describe("staff sign-in", () => {
  it("gives a username, a temporary password and chosen roles", async () => {
    handlers.list_employees = () => [{ id: "e-1", employee_number: "E1", full_name: "Asha Ali", phone: null, email: null, job_title: "Seller", home_branch_id: null, linked_user_id: null, status: "active" }];
    handlers.list_roles = () => [{ id: "r-0", name: "Owner", isSystem: true }, { id: "r-1", name: "Seller", isSystem: false }, { id: "r-2", name: "Cashier", isSystem: false }];
    handlers.sync_status = () => alone;
    handlers.list_branches = () => [];
    handlers.list_staff_accounts = () => [];
    handlers.save_staff_account = ({ input }) => ({ ...(input as object), login: "asha", userId: "u-2", roles: [] });
    const props = allow(["employee.view", "role.assign", "role.view"]);
    render(<EmployeesScreen {...props} />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign-in for Asha Ali" }));
    // The role that matches the position is offered first, and the owner's role never.
    expect((screen.getByLabelText("Seller") as HTMLInputElement).checked).toBe(true);
    expect(screen.queryByLabelText("Owner")).toBeNull();
    press("Suggest");
    const password = (screen.getByLabelText("Temporary password") as HTMLInputElement).value;
    expect(password).toMatch(/^([a-z2-9]{4}-){3}[a-z2-9]{4}$/);
    press("Save sign-in");
    expect(await screen.findByText(password)).toBeTruthy();
    expect(calls("save_staff_account")[0]).toEqual({ input: { employeeId: "e-1", login: "asha", temporaryPassword: password, roles: [{ roleId: "r-1", branchId: null }] } });
  });

  const person = { id: "e-1", employee_number: "E1", full_name: "Asha Ali", phone: null, email: null, job_title: "Seller", home_branch_id: "b-2" as string | null, linked_user_id: null, status: "active" };
  const seller = { id: "r-1", name: "Seller", isSystem: false };
  const branch = (id: string, code: string, name: string) => ({ id, code, name, isActive: true });

  it("sends an invitation to someone who works at another branch", async () => {
    handlers.list_employees = () => [person];
    handlers.list_roles = () => [seller];
    handlers.list_staff_accounts = () => [];
    handlers.list_branches = () => [branch("b-1", "MAIN", "Main"), branch("b-2", "ARU", "Arusha")];
    handlers.sync_status = () => connected;
    handlers.sign_in_place = () => ({ businessName: "Darlene", branchName: "Main", takesInvitations: true, byManager: false });
    handlers.save_staff_account = ({ input }) => ({ ...(input as object), userId: "u-9" });
    handlers.invite_person = () => ({ code: personCode, branchName: "Arusha", person: "Asha Ali", login: "asha", expiresAt: "" });
    render(<EmployeesScreen {...allow(["employee.view", "role.assign", "role.view"], true)} />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign-in for Asha Ali" }));
    expect(screen.queryByLabelText("Temporary password")).toBeNull();
    press("Save sign-in");
    const text = (await screen.findByLabelText("Invitation") as HTMLTextAreaElement).value;
    expect(text).toContain("Asha Ali, you are invited to Darlene, Arusha.");
    expect(readInvitation(text)).toEqual({ address: "", code: personCode, newDevice: false });
    expect(calls("save_staff_account")[0]).toEqual({ input: { employeeId: "e-1", login: "asha", temporaryPassword: null, roles: [{ roleId: "r-1", branchId: "b-2" }] } });
    expect(calls("invite_person")).toEqual([{ userId: "u-9", branchId: "b-2" }]);
  });

  it("lets the manager of a branch add people only there, and no other manager", async () => {
    handlers.list_employees = () => [person];
    handlers.list_roles = () => [seller, { id: "r-9", name: "Branch Manager", isSystem: false }];
    handlers.list_staff_accounts = () => [];
    handlers.list_branches = () => [branch("b-2", "ARU", "Arusha")];
    handlers.sync_status = () => ({ ...connected, joined: true, branchId: "b-2" });
    handlers.create_employee = () => person;
    const { access, ...rest } = allow(["employee.view", "employee.create", "role.assign"], false, true);
    render(<EmployeesScreen {...rest} access={{ ...access, canEverywhere: () => false }} />);
    fireEvent.click(await screen.findByRole("button", { name: "Sign-in for Asha Ali" }));
    expect(screen.getByLabelText("Temporary password")).toBeTruthy();
    expect(screen.queryByLabelText("Branch Manager")).toBeNull();
    press("＋ Add employee");
    expect(screen.queryByLabelText("Works at")).toBeNull();
    type("Employee number", "ARU-1"); type("Full name", "Juma Ali"); press("Save employee");
    await waitFor(() => expect(calls("create_employee")[0]).toMatchObject({ input: { homeBranchId: "b-2" } }));
  });
});

describe("backup", () => {
  it("shows the recovery code once and asks for it back", async () => {
    let ready = false;
    handlers.backup_status = () => ({ codeConfirmedAt: ready ? "2026-12-30T00:00:00Z" : null, settings: null, sameDrive: null, overdue: false, backups: [] });
    handlers.new_recovery_code = () => ({ id: "k-1", code: "AAAA-BBBB" });
    handlers.confirm_recovery_code = ({ code }) => { if (code !== "aaaa bbbb") throw { code: "invalid", message: "That is not the recovery code. Check each group.", field: "code" }; ready = true; return null; };
    render(<BackupPanel owner notify={vi.fn()} onSignedOut={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Make my recovery code" }));
    press("Show my code");
    expect(await screen.findByText("AAAA")).toBeTruthy();
    press("I have written it down");
    expect(screen.queryByText("AAAA")).toBeNull();
    const box = screen.getByRole("textbox", { name: "Recovery code" });
    fireEvent.change(box, { target: { value: "wrong" } });
    press("Finish");
    expect(await screen.findByText(/not the recovery code/)).toBeTruthy();
    fireEvent.change(box, { target: { value: "aaaa bbbb" } });
    press("Finish");
    expect(await screen.findByText("Step 2: Where and how often")).toBeTruthy();
  });
});

describe("money", () => {
  const account = { id: "a-1", name: "Cash", kind: "cash", branchId: "b-1", branchName: "Main", isDefault: true, isActive: true, version: 1, balance: "5,000", hasOpening: true, openShift: { id: "s-1", openedByName: "Asha", openedAt: "2026-12-30 08:00" }, countPending: false };
  it("asks why only after a count differs, and never shows the expected amount first", async () => {
    handlers.list_money_accounts = () => [account];
    handlers.list_money_counts = () => [];
    handlers.submit_money_count = ({ input }) => { if (!(input as { reason: string | null }).reason) throw { code: "invalid", message: "The records show TZS 5,000. Say why it differs.", field: "reason" }; return { difference: "-1,000", status: "pending" }; };
    const props = allow(["cash.close"]);
    render(<MoneyModule {...props} />);
    fireEvent.click(await screen.findByRole("button", { name: "Close shift" }));
    expect(document.body.textContent).not.toContain("5,000");
    type(/Cash counted/, "4000");
    fireEvent.click(within(screen.getByRole("region", { name: /Close the shift/ })).getByRole("button", { name: "Close shift" }));
    fireEvent.change(await screen.findByLabelText("Why is it different?"), { target: { value: "Change given wrongly" } });
    fireEvent.click(within(screen.getByRole("region", { name: /Close the shift/ })).getByRole("button", { name: "Close shift" }));
    await waitFor(() => expect(props.notify).toHaveBeenCalledWith("Shift closed. Difference TZS -1,000, waiting for a decision."));
    const [first, second] = calls("submit_money_count");
    expect(second!.input).toEqual({ accountId: "a-1", counted: "4000", reason: "Change given wrongly", closeShift: true, acceptNow: false });
    expect(first!.requestId).not.toBe(second!.requestId);
  });
});

describe("supplier invoice", () => {
  it("is copied from a delivery with other charges, and the total is typed", async () => {
    const line = { id: "l-1", orderLineId: null, productId: "p-1", sku: "S-1", productName: "Sugar", unitName: "Bag", quantity: "5", baseUnit: "bag", accepted: "5", damaged: "0", invoiced: "0", returned: "0", toInvoice: "5", returnable: "5", unitCost: "100", differenceNote: "" };
    const receipt = { id: "g-1", number: "MAIN-GRN-1", supplierId: "s-1", supplierName: "Mills", branchId: "b-1", isReversed: false, lines: [line] };
    handlers.get_goods_receipt = () => receipt;
    handlers.list_goods_receipts = () => ({ items: [receipt], hasMore: false });
    handlers.get_supplier = () => ({ id: "s-1", name: "Mills", phone: "", paymentTermsDays: 30, credit: "0", owed: "0" });
    let sent = 0;
    handlers.record_supplier_invoice = () => { sent += 1; if (sent === 1) throw { code: "invalid", message: "The lines add up to TZS 550, not the total entered.", field: "total" }; return { id: "i-1", number: "MAIN-BIL-1", supplierName: "Mills", currency: "TZS", outstanding: "550" }; };
    handlers.get_supplier_invoice = () => { throw new Error("not needed"); };
    render(<InvoicesScreen {...allow(["supplier.view", "supplier_invoice.record"])} open={vi.fn()} startId="receipt:g-1" />);
    fireEvent.change(await screen.findByLabelText("Amount for Sugar, MAIN-GRN-1"), { target: { value: "500" } });
    press("＋ Add a charge");
    type("What for, charge 1", "Transport");
    type("Amount, charge 1", "50");
    type(/Invoice total/, "500");
    press("Record invoice");
    expect(await screen.findByText(/add up to TZS 550/)).toBeTruthy();
    type(/Invoice total/, "550");
    press("Record invoice");
    await waitFor(() => expect(calls("record_supplier_invoice")).toHaveLength(2));
    const [first, second] = calls("record_supplier_invoice");
    expect(second!.requestId).toBe(first!.requestId);
    expect((second!.input as { lines: unknown[] }).lines).toEqual([
      { receiptLineId: "l-1", quantity: "5", inBaseUnits: true, description: null, amount: "500" },
      { receiptLineId: null, quantity: null, inBaseUnits: false, description: "Transport", amount: "50" },
    ]);
  });
});

const figures = { branchId: "b-1", name: "Main", isHere: true, sales: 3, sold: "9,000", returned: "1,000", net: "8,000", cash: "5,000", bank: "0", mobileMoney: "3,000", lastSaleAt: heard, lastSeenAt: heard };
describe("several branches", () => {
  it("shows the owner every branch, and says which one was not heard from", async () => {
    handlers.sync_status = () => connected;
    handlers.available_reports = () => [];
    handlers.all_branches = () => ({ currency: "TZS", branches: [figures, { ...figures, branchId: "b-2", name: "Arusha", isHere: false, net: "2,000", lastSeenAt: "2026-01-01T00:00:00Z" }], total: { ...figures, name: "", net: "10,000" } });
    handlers.stock_everywhere = () => ({ branches: [{ id: "b-1", name: "Main" }, { id: "b-2", name: "Arusha" }], products: [{ productId: "p-1", sku: "SUG-1", name: "Sugar", unit: "kg", quantities: ["4", "6"], total: "10" }], more: false });
    render(<ReportsModule {...allow([], true)} />);
    fireEvent.click(await screen.findByRole("tab", { name: "All branches" }));
    expect(await screen.findByText("TZS 10,000")).toBeTruthy();
    expect(calls("all_branches")[0]).toEqual({ dateFrom: "2026-12-30", dateTo: "2026-12-30" });
    expect(screen.getByText("Not heard from for more than a day: Arusha.")).toBeTruthy();
    expect(calls("stock_everywhere")).toHaveLength(0);
    type("Product name or SKU", " sugar ");
    press("Find");
    expect(within(await screen.findByRole("row", { name: /Sugar/ })).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["SugarSUG-1 · kg", "4", "6", "10"]);
    expect(calls("stock_everywhere")).toEqual([{ search: "sugar" }]);
  });

  it("offers it to nobody else", async () => {
    handlers.available_reports = () => [];
    handlers.sync_status = () => ({ ...connected, joined: true });
    render(<ReportsModule {...allow([], true)} />);
    await waitFor(() => expect(calls("sync_status")).toHaveLength(1));
    expect(await screen.findByText("No reports")).toBeTruthy();
    expect(screen.queryByRole("tab", { name: "All branches" })).toBeNull();
    cleanup();
    render(<ReportsModule {...allow([])} />);
    expect(await screen.findByText("No reports")).toBeTruthy();
    expect(calls("sync_status")).toHaveLength(1);
  });

  it("connects with only the address of the Supabase project, and copies the texts to paste there", async () => {
    let status = { ...connected, state: "local_only", serverUrl: null as string | null };
    const writeText = vi.fn(async () => undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    handlers.sync_status = () => status;
    handlers.connect_service = () => { status = connected; return null; };
    handlers.list_computers = () => [];
    handlers.list_sync_conflicts = () => [];
    render(<ComputersPanel access={allow(["device.view"], true).access} notify={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "I have none yet" }));
    press("Copy the first text");
    press("Copy the second text");
    expect(writeText.mock.calls.map(([text]: unknown[]) => String(text).includes("CREATE SCHEMA"))).toEqual([true, false]);
    type("Address", "https://supabase.com/dashboard/project/abcdefghijklmnopqrst/functions");
    type("Set-up code", "BM1-x");
    press("Connect");
    await waitFor(() => expect(calls("connect_service")[0]).toMatchObject({ serverUrl: "https://abcdefghijklmnopqrst.supabase.co/functions/v1/bm" }));
    expect(await screen.findByText("Up to date with your other computers")).toBeTruthy();
  });

  it("opens a branch with its manager, and gives the whole message to send", async () => {
    handlers.sync_status = () => connected;
    handlers.sign_in_place = () => ({ businessName: "Darlene", branchName: "Main", takesInvitations: true, byManager: false });
    handlers.list_branches = () => [{ id: "b-1", code: "MAIN", name: "Main", isActive: true }];
    handlers.list_computers = () => [{ deviceId: "d-1", branchId: "b-1", numberPrefix: "MAIN", status: "active", enrolledAt: heard, lastSeenAt: heard }];
    handlers.list_staff_accounts = () => [];
    handlers.open_branch = () => ({ code: newCode, branchName: "Arusha Mjini", person: "Amina Juma", login: "amina", expiresAt: "" });
    render(<ComputersPanel access={allow(["device.view"], true).access} notify={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "＋ Add a branch" }));
    fireEvent.change(await screen.findByLabelText("Branch name"), { target: { value: "Arusha Mjini" } });
    type("Manager's full name", "Amina Juma");
    press("Make invitation");
    const text = (await screen.findByLabelText("Invitation") as HTMLTextAreaElement).value;
    expect(calls("open_branch")).toEqual([{ input: { branchId: null, name: "Arusha Mjini", numberPrefix: "ARUSHAMJINI", manager: { employeeId: null, fullName: "Amina Juma", phone: null, login: "amina" } } }]);
    expect(text).toContain("releases/latest");
    // The link to download the program is not taken for the address of the service.
    expect(readInvitation(`Habari!\n${text}\nAsante https://example.com`)).toEqual({ address: connected.serverUrl, code: newCode, newDevice: true });
  });

  it("lets someone join with the whole message, straight into their own account", async () => {
    handlers.join_service = () => "amina";
    handlers.login = () => ({ ...owner, displayName: "Amina", isOwner: false });
    const entered = vi.fn();
    render(<SetupScreen onReady={vi.fn()} onLogin={entered} />);
    press(/Join my business/);
    const join = (text: string) => { type("Invitation", text); type("Your own password", "my own long words"); type("Type it again", "my own long words"); press("Join"); };
    join(newCode);
    expect(await screen.findByText(/not the whole invitation/)).toBeTruthy();
    join(`Karibu\n${personCode}`);
    expect(await screen.findByText(/that your branch already has/)).toBeTruthy();
    expect(calls("join_service")).toHaveLength(0);
    join(`Habari! Fungua hii: https://abc.supabase.co/functions/v1/bm\n${newCode}\nAsante`);
    await waitFor(() => expect(entered).toHaveBeenCalled());
    expect(calls("join_service")[0]).toEqual({ serverUrl: "https://abc.supabase.co/functions/v1/bm", code: newCode, password: "my own long words" });
    expect(calls("login")[0]).toMatchObject({ login: "amina", password: "my own long words" });
  });

  it("says whose sign-in page it is, and takes an invitation there", async () => {
    handlers.sign_in_place = () => ({ businessName: "Darlene", branchName: "Arusha", takesInvitations: true, byManager: true });
    handlers.accept_invitation = () => "juma";
    handlers.login = () => ({ ...owner, displayName: "Juma", isOwner: false });
    const entered = vi.fn();
    render(<LoginScreen message={null} onLogin={entered} />);
    expect(await screen.findByText("Sign in to Darlene · Arusha.")).toBeTruthy();
    press("Forgot your password?");
    expect(screen.getByText(/ask your manager for a new temporary password/)).toBeTruthy();
    press("← Back to sign in");
    press("I have an invitation");
    type("Invitation", `Juma, karibu\n${personCode}`); type("Your own password", "my own long words"); type("Type it again", "my own long words"); press("Join");
    await waitFor(() => expect(entered).toHaveBeenCalled());
    expect(calls("accept_invitation")).toEqual([{ code: personCode, password: "my own long words" }]);
  });
});

describe("reports", () => {
  it("shows what Rust worked out, marks unknown figures and saves the same report", async () => {
    handlers.available_reports = () => [{ kind: "profit", title: "Profit estimate", group: "Money", asAtNow: false }, { kind: "stock_on_hand", title: "Stock on hand", group: "Stock", asAtNow: true }];
    handlers.run_report = ({ request }) => ({ ...(request as object), title: "Profit estimate", branches: ["Main"], currency: "TZS", generatedAt: "2026-12-30T00:00:00Z", generatedBy: "x", columns: [{ key: "line", label: "Line", type: "text" }, { key: "amount", label: "Amount", type: "money" }], rows: [{ link: null, cells: ["Net sales", "900"] }, { link: null, cells: ["Gross profit", null] }], totals: [null, null], notes: ["Costs are estimates."] });
    handlers.save_report = () => "C:\\profit.csv";
    const props = allow(["cash.view", "report.export"]);
    render(<ReportsModule {...props} />);
    expect(await screen.findByText("900")).toBeTruthy();
    expect(screen.getByText("Not known")).toBeTruthy();
    expect(screen.getByText("Costs are estimates.")).toBeTruthy();
    type("Period", "Last month");
    await waitFor(() => expect(calls("run_report").at(-1)).toEqual({ request: { kind: "profit", dateFrom: "2026-11-01", dateTo: "2026-11-30", branchId: null } }));
    press(/Save for Excel/);
    await waitFor(() => expect(props.notify).toHaveBeenCalledWith(expect.stringContaining("C:\\profit.csv")));
    type("Report", "stock_on_hand");
    await waitFor(() => expect(calls("run_report").at(-1)).toEqual({ request: { kind: "stock_on_hand", dateFrom: null, dateTo: null, branchId: null } }));
  });
});
