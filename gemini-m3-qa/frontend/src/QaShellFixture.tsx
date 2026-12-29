import React, { useState } from "react";

export const APPROVED_NAV_GROUPS = [
  "Dashboard",
  "Business Administration",
  "Products & Inventory",
  "Sales & Customers",
  "Purchasing & Suppliers",
  "Cash & Expenses",
  "Reports & Audit"
] as const;

export type NavGroup = (typeof APPROVED_NAV_GROUPS)[number];

export interface QaShellFixtureProps {
  status: "loading" | "ready" | "error";
  errorMessage?: string;
  offline?: boolean;
  onRetry?: () => void;
}

export const QaShellFixture: React.FC<QaShellFixtureProps> = ({
  status,
  errorMessage = "Unable to open local database.",
  offline = false,
  onRetry
}) => {
  const [activeGroup, setActiveGroup] = useState<NavGroup>("Dashboard");

  if (status === "loading") {
    return (
      <main role="status" aria-live="polite" data-testid="startup-loading">
        Initializing local workspace...
      </main>
    );
  }

  if (status === "error") {
    return (
      <main role="alert" data-testid="startup-error">
        <p>{errorMessage}</p>
        <button type="button" onClick={onRetry}>
          Retry Startup
        </button>
      </main>
    );
  }

  return (
    <div data-testid="qa-shell">
      <header>
        <span data-testid="connectivity-badge">
          {offline ? "Offline Mode" : "Online"}
        </span>
      </header>
      <nav aria-label="Primary Navigation">
        <ul>
          {APPROVED_NAV_GROUPS.map((group) => (
            <li key={group}>
              <button
                type="button"
                aria-current={activeGroup === group ? "page" : undefined}
                onClick={() => setActiveGroup(group)}
              >
                {group}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <main>
        <h1 data-testid="active-group">{activeGroup}</h1>
      </main>
    </div>
  );
};
