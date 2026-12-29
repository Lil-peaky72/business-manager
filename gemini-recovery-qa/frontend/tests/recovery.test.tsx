import React from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { RecoveryFixture } from "../src/RecoveryFixture";

describe("RecoveryFixture startup failure UI", () => {
  it("renders recovery code, detail, and triggers restore/retry actions via keyboard", async () => {
    const user = userEvent.setup();
    const onRestoreBackup = vi.fn();
    const onRetryStartup = vi.fn();

    render(
      <RecoveryFixture
        code="CORRUPTED_DATABASE"
        detail="Integrity check failed on local database."
        onRestoreBackup={onRestoreBackup}
        onRetryStartup={onRetryStartup}
      />
    );

    expect(screen.getByRole("alert")).toHaveTextContent("CORRUPTED_DATABASE");
    expect(screen.getByTestId("recovery-detail")).toHaveTextContent("Integrity check failed on local database.");

    const restoreBtn = screen.getByRole("button", { name: /restore from backup/i });
    const retryBtn = screen.getByRole("button", { name: /retry startup/i });

    await user.tab();
    expect(restoreBtn).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(onRestoreBackup).toHaveBeenCalledTimes(1);

    await user.tab();
    expect(retryBtn).toHaveFocus();
    await user.keyboard(" ");
    expect(onRetryStartup).toHaveBeenCalledTimes(1);
  });
});
