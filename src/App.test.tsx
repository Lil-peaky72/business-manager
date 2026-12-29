import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { StartupReport } from "./commands";
import { modules } from "./navigation";

const started = (): StartupReport => ({
  outcome: "started",
  appVersion: "0.1.0",
  database: { schemaVersion: 1 },
  config: { language: "en" },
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
    expect(await screen.findByText("Local database ready")).toBeTruthy();
  });

  it("explains a failure and retries", async () => {
    const start = vi
      .fn<() => Promise<StartupReport>>()
      .mockResolvedValueOnce({ outcome: "failed", step: "database_initialize", code: "locked" })
      .mockResolvedValueOnce(started());
    render(<App start={start} />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/Another program.*Opening the local database.*locked/);
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Local database ready")).toBeTruthy();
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

describe("navigation", () => {
  it("lists the seven approved modules in order and opens each", async () => {
    render(<App start={async () => started()} />);
    await screen.findByRole("navigation");
    const names = [
      "Dashboard",
      "Business Administration",
      "Products & Inventory",
      "Sales & Customers",
      "Purchasing & Suppliers",
      "Cash & Expenses",
      "Reports & Audit",
    ];
    expect(modules.map((m) => m.name)).toEqual(names);
    for (const name of names) {
      const button = screen.getByRole("button", { name });
      fireEvent.click(button);
      expect(button.getAttribute("aria-current")).toBe("page");
      expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(name);
    }
  });
});
