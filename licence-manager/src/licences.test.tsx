const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { Customer } from "./api";
import trust from "../../src-tauri/resources/trust/licence-keys.json";

const settings = { username: "dev@example.com", contact: "dev@example.com", phone: "+255700000000", trialDays: 14, place: "gitHub", target: "dev/licences", branch: "main", hasToken: true, address: "https://example.com", buildText: "{}", waiting: 0 };
const customer: Customer = { id: "BM-1", businessName: "Duka Ltd", contact: { phone: "", email: "", note: "" }, state: "active", terms: { edition: "Standard", startsOn: "2027-01-01", endsOn: "2027-12-31", graceDays: 7, branches: 1, computers: 1, users: null, onlineEveryDays: null, message: "" }, closesOn: "2028-01-07", daysLeft: 300, published: true, computers: [{ deviceId: "d-1", appVersion: "0.1.0", addedOn: "2027-01-01" }], history: [{ on: "2027-01-01", action: "Approved", reason: "", endsOn: "2027-12-31" }] };
let answers: Record<string, unknown>;
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

beforeEach(() => {
  answers = { owner: "dev@example.com", sign_in: settings, customers: [customer], customer, settings, licence_text: "BML1.text", end_date: "2027-12-31", deliver: { sent: 1, problem: null }, decide: customer, approve: customer };
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => { if (!(command in answers)) throw new Error(`unexpected command ${command}`); const answer = answers[command]; if (answer instanceof Error || (answer as { code?: string } | null)?.code) throw answer; return answer; });
});
afterEach(cleanup);
const enter = async () => { render(<App />); fireEvent.change(await screen.findByLabelText("Password"), { target: { value: "x" } }); press("Sign in"); await screen.findByText("Duka Ltd"); };

describe("licence manager", () => {
  it("says so when Business Manager would refuse what this key signs", async () => {
    answers.settings = { ...settings, buildText: JSON.stringify(trust) };
    await enter();
    expect(screen.queryByRole("alert")).toBeNull();
    cleanup();
    answers.settings = { ...settings, buildText: JSON.stringify({ ...trust, keys: [{ id: "00", publicKey: "00" }] }) };
    await enter();
    expect((await screen.findByRole("alert")).textContent).toContain("does not know the key");
  });

  it("approves a request on the developer's terms and puts it online", async () => {
    answers.read_request = { businessName: "New Shop", deviceId: "d-9", appVersion: "0.1.0", customerId: null, knownComputer: false };
    await enter();
    press("Approve a request");
    fireEvent.change(screen.getByLabelText("Request text"), { target: { value: "BMR1.x" } });
    press("Read request");
    expect(await screen.findByText("New Shop")).toBeTruthy();
    expect(await screen.findByText("The last paid day is 31 Dec 2027.")).toBeTruthy();
    press("Approve");
    expect(await screen.findByText(/pick it up by itself/)).toBeTruthy();
    expect(calls("approve")[0]).toMatchObject({ text: "BMR1.x", terms: { endsOn: "2027-12-31", computers: 1 } });
  });

  it("asks a customer to go online only when that was chosen and is possible", async () => {
    answers.read_request = { businessName: "New Shop", deviceId: "d-9", appVersion: "0.2.0", customerId: null, knownComputer: false };
    await enter();
    const ask = async () => { press("Approve a request"); fireEvent.change(await screen.findByLabelText("Request text"), { target: { value: "BMR1.x" } }); press("Read request"); return await screen.findByLabelText("Must go online") as HTMLSelectElement; };
    const choice = await ask();
    await waitFor(() => expect(choice.disabled).toBe(false));
    expect(choice.value).toBe("");
    fireEvent.change(choice, { target: { value: "30" } });
    await screen.findByText("The last paid day is 31 Dec 2027.");
    press("Approve");
    await screen.findByText(/pick it up by itself/);
    expect(calls("approve")[0]).toMatchObject({ terms: { onlineEveryDays: 30, endsOn: "2027-12-31" } });
    answers.settings = { ...settings, place: "nowhere" };
    const without = await ask();
    expect(await screen.findByText("Set up online approvals under Settings first.")).toBeTruthy();
    expect(without.disabled).toBe(true);
  });

  it("does not hide that an approval could not be sent", async () => {
    answers.deliver = { sent: 0, problem: "GitHub cannot be reached now." };
    await enter();
    press("Open Duka Ltd");
    fireEvent.click(await screen.findByRole("button", { name: "Pause" }));
    const dialog = within(await screen.findByRole("dialog"));
    fireEvent.change(dialog.getByLabelText("Why (only you see this)"), { target: { value: "Not paid" } });
    fireEvent.change(dialog.getByLabelText("Message to the customer (optional)"), { target: { value: "Call me" } });
    fireEvent.click(dialog.getByRole("button", { name: "Pause licence" }));
    expect(await screen.findByText(/not online yet: GitHub cannot be reached/)).toBeTruthy();
    expect(calls("decide")[0]).toEqual({ id: "BM-1", decision: "pause", reason: "Not paid", message: "Call me" });
  });

  it("goes back to the sign-in page when the file was closed", async () => {
    await enter();
    answers.settings = { code: "refused", message: "Sign in again to continue.", field: null };
    press("Settings");
    expect(await screen.findByText("Signed out after a while without use.")).toBeTruthy();
  });

  it("shows the recovery code once at the first use", async () => {
    answers.owner = null;
    answers.set_up = { settings, recoveryCode: "AAAA-BBBB" };
    render(<App />);
    fireEvent.change(await screen.findByLabelText("Password"), { target: { value: "long enough words" } });
    fireEvent.change(screen.getByLabelText("Type it again"), { target: { value: "long enough words" } });
    press("Create");
    expect(await screen.findByText("AAAA")).toBeTruthy();
    press("I have written it down");
    await waitFor(() => expect(screen.queryByText("AAAA")).toBeNull());
  });
});
