import React from "react";
import { render, screen, fireEvent } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { APPROVED_NAV_GROUPS, QaShellFixture } from "../src/QaShellFixture";

describe("Milestone 3 Frontend QA Shell Fixture", () => {
  it("renders all 7 approved navigation groups and switches active view", () => {
    render(<QaShellFixture status="ready" />);
    const buttons = screen.getAllByRole("button");
    expect(buttons).toHaveLength(APPROVED_NAV_GROUPS.length);

    fireEvent.click(screen.getByRole("button", { name: "Purchasing & Suppliers" }));
    expect(screen.getByTestId("active-group")).toHaveTextContent("Purchasing & Suppliers");
    expect(screen.getByRole("button", { name: "Purchasing & Suppliers" })).toHaveAttribute(
      "aria-current",
      "page"
    );
  });

  it("shows loading state with status landmark and live region", () => {
    render(<QaShellFixture status="loading" />);
    const loading = screen.getByRole("status");
    expect(loading).toHaveAttribute("aria-live", "polite");
    expect(loading).toHaveTextContent(/initializing/i);
  });

  it("shows error state with alert landmark and triggers retry callback", async () => {
    const user = userEvent.setup();
    const onRetry = vi.fn();
    render(<QaShellFixture status="error" errorMessage="Key missing" onRetry={onRetry} />);

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Key missing");

    const retryBtn = screen.getByRole("button", { name: /retry startup/i });
    await user.tab();
    expect(retryBtn).toHaveFocus();

    await user.keyboard("{Enter}");
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("displays offline mode indicator", () => {
    render(<QaShellFixture status="ready" offline />);
    expect(screen.getByTestId("connectivity-badge")).toHaveTextContent("Offline Mode");
  });

  describe("ARIA landmarks and keyboard focus", () => {
    it("exposes navigation, banner, and main landmarks in the ready shell", () => {
      render(<QaShellFixture status="ready" />);

      expect(screen.getByRole("banner")).toBeInTheDocument();
      expect(screen.getByRole("navigation", { name: /primary navigation/i })).toBeInTheDocument();
      expect(screen.getByRole("main")).toBeInTheDocument();
      expect(screen.getByRole("heading", { level: 1, name: "Dashboard" })).toBeInTheDocument();
    });

    it("moves focus forward and backward across navigation items with Tab and Shift+Tab", async () => {
      const user = userEvent.setup();
      render(<QaShellFixture status="ready" />);

      const navButtons = APPROVED_NAV_GROUPS.map((group) =>
        screen.getByRole("button", { name: group })
      );

      await user.tab();
      expect(navButtons[0]).toHaveFocus();

      await user.tab();
      expect(navButtons[1]).toHaveFocus();

      await user.tab();
      expect(navButtons[2]).toHaveFocus();

      await user.keyboard("{Shift>}{Tab}{/Shift}");
      expect(navButtons[1]).toHaveFocus();
    });

    it("activates a focused navigation item via Enter and Space keys", async () => {
      const user = userEvent.setup();
      render(<QaShellFixture status="ready" />);

      const cashBtn = screen.getByRole("button", { name: "Cash & Expenses" });
      cashBtn.focus();
      expect(cashBtn).toHaveFocus();

      await user.keyboard("{Enter}");
      expect(screen.getByTestId("active-group")).toHaveTextContent("Cash & Expenses");
      expect(cashBtn).toHaveAttribute("aria-current", "page");

      const reportsBtn = screen.getByRole("button", { name: "Reports & Audit" });
      reportsBtn.focus();
      await user.keyboard(" ");
      expect(screen.getByTestId("active-group")).toHaveTextContent("Reports & Audit");
      expect(reportsBtn).toHaveAttribute("aria-current", "page");
    });

    it("documents roving Arrow key behavior for production nav integration", () => {
      render(<QaShellFixture status="ready" />);

      const first = screen.getByRole("button", { name: APPROVED_NAV_GROUPS[0] });
      const second = screen.getByRole("button", { name: APPROVED_NAV_GROUPS[1] });
      first.focus();

      fireEvent.keyDown(first, { key: "ArrowDown" });
      expect(first).toHaveFocus();
      expect(second).not.toHaveFocus();
    });
  });
});
