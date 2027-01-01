// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
// Read when the program starts, so it is set before the screens are loaded.
vi.hoisted(() => Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (Linux; Android 14; Pixel 5) Chrome/120.0 Mobile", configurable: true }));

import { BackupPanel, Download } from "./system/BackupPanel";
import { UpdateBar } from "./system/updates";
import { say, t } from "./i18n";
import { printPage, watchTables } from "./phone";

const folder = "/storage/emulated/0/Android/data/app/files/Documents";
const file = { id: "b1", folder, fileName: "duka.bmbackup", sizeBytes: 2_000_000, automatic: false, createdAt: "2026-12-30T10:00:00Z", found: true, currentCode: true };
let answers: Record<string, unknown>;
const asked = () => invoke.mock.calls.map(([command]) => command as string);
beforeEach(() => {
  answers = { backup_status: { codeConfirmedAt: "2026-12-30T09:00:00Z", settings: null, sameDrive: true, overdue: false, backups: [file] }, choose_folder: folder };
  invoke.mockReset();
  invoke.mockImplementation((command: string) => Promise.resolve(answers[command]));
});
afterEach(cleanup);

it("says phone where the texts say computer", () => {
  expect(t("If this computer is lost or stolen, everything on it is lost. Two short steps prevent that.")).toBe("If this phone is lost or stolen, everything on it is lost. Two short steps prevent that.");
  expect(say("This computer's date is earlier than it was before. Correct the date in Windows.")).toBe("This phone's date is earlier than it was before. Correct the date in the phone's settings.");
});

it("keeps backups in the app's own folder and sends a copy out of the phone", async () => {
  render(<BackupPanel owner notify={() => {}} onSignedOut={() => {}} />);
  await screen.findByText("Step 2: How often");
  expect(screen.queryByText("Backup folder")).toBeNull();
  expect(screen.queryByText(/USB/)).toBeNull();
  fireEvent.click(screen.getByText("Save backup settings"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_backup_settings", { input: { folder, everyDays: 1, keepLast: 30 } }));
  fireEvent.click(await screen.findByText("Send a copy"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("share_file", { path: `${folder}/duka.bmbackup` }));
});

it("offers the downloaded information to another app", async () => {
  answers.export_all_records = { folder: `${folder}/Business Manager 2026-12-30`, files: 20, rows: 100 };
  const notify = vi.fn();
  render(<Download notify={notify} />);
  fireEvent.click(screen.getByText("Download my information"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("share_file", { path: `${folder}/Business Manager 2026-12-30/All records.xlsx` }));
  await waitFor(() => expect(notify).toHaveBeenCalled());
});

it("explains that the phone installs a new version itself", async () => {
  answers.update_state = { current: "0.3.0", found: { version: "0.4.0", notes: "", notesSw: null }, stage: "idle", percent: null };
  render(<UpdateBar />);
  fireEvent.click(await screen.findByText("Update now"));
  await screen.findByText(/press Install/);
  fireEvent.click(screen.getAllByText("Update now")[1]!);
  await waitFor(() => expect(asked()).toContain("install_update"));
  await waitFor(() => expect(screen.queryByText(/press Install/)).toBeNull());
});

it("prints with the phone's own print window", async () => {
  const print = vi.spyOn(window, "print").mockImplementation(() => {});
  const done = printPage("Receipt 7");
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("print_page", { title: "Receipt 7" }));
  document.dispatchEvent(new Event("visibilitychange"));
  await done;
  expect(print).not.toHaveBeenCalled();
});

it("gives each cell the heading of its column when a table is read as cards", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  render(<table><thead><tr><th>Name</th><th>Owes</th></tr></thead><tbody><tr><td>Juma</td><td>5,000</td></tr></tbody></table>);
  watchTables();
  expect(screen.getByText("5,000").dataset.label).toBe("Owes");
  render(<table><thead><tr><th>Product</th><th>Total</th></tr></thead><tbody><tr><td colSpan={2}>Nothing yet</td></tr><tr><td>Soap</td><td>900</td></tr></tbody></table>);
  await waitFor(() => expect(screen.getByText("900").dataset.label).toBe("Total"));
  expect(screen.getByText("Nothing yet").dataset.label).toBe("");
  vi.unstubAllGlobals();
});
