import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { APPROVED_NAV_GROUPS, QaShellFixture } from "../src/QaShellFixture";

describe("independent shell fixture checks", () => {
  it("exposes the seven approved navigation groups and changes the active group", async () => {
    const user = userEvent.setup();
    render(<QaShellFixture status="ready" />);

    expect(screen.getByRole("navigation", { name: "Primary navigation" })).toBeInTheDocument();
    for (const group of APPROVED_NAV_GROUPS) {
      expect(screen.getByRole("button", { name: group })).toBeInTheDocument();
    }

    await user.click(screen.getByRole("button", { name: "Purchasing & Suppliers" }));
    expect(screen.getByRole("heading", { name: "Purchasing & Suppliers" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Purchasing & Suppliers" })).toHaveAttribute("aria-current", "page");
  });

  it("announces loading state accessibly", () => {
    render(<QaShellFixture status="loading" />);
    expect(screen.getByRole("status")).toHaveAttribute("aria-live", "polite");
  });

  it("shows startup failure and invokes retry", async () => {
    const user = userEvent.setup();
    const onRetry = vi.fn();
    render(<QaShellFixture status="error" errorMessage="Database unavailable" onRetry={onRetry} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Database unavailable");
    await user.click(screen.getByRole("button", { name: "Retry startup" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("makes offline state visible", () => {
    render(<QaShellFixture status="ready" offline />);
    expect(screen.getByLabelText("Connection status")).toHaveTextContent("Offline mode");
  });
});
