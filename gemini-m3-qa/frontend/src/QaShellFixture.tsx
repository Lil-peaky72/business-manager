import { useState } from "react";

export const APPROVED_NAV_GROUPS = [
  "Dashboard",
  "Business Administration",
  "Products & Inventory",
  "Sales & Customers",
  "Purchasing & Suppliers",
  "Cash & Expenses",
  "Reports & Audit"
] as const;

type NavGroup = (typeof APPROVED_NAV_GROUPS)[number];

export interface QaShellFixtureProps {
  status: "loading" | "ready" | "error";
  errorMessage?: string;
  offline?: boolean;
  onRetry?: () => void;
}

export function QaShellFixture({
  status,
  errorMessage = "Unable to open the local workspace.",
  offline = false,
  onRetry
}: QaShellFixtureProps) {
  const [activeGroup, setActiveGroup] = useState<NavGroup>("Dashboard");

  if (status === "loading") {
    return <main role="status" aria-live="polite">Initializing local workspace…</main>;
  }

  if (status === "error") {
    return (
      <main role="alert">
        <p>{errorMessage}</p>
        <button type="button" onClick={onRetry}>Retry startup</button>
      </main>
    );
  }

  return (
    <div>
      <header>
        <span aria-label="Connection status">{offline ? "Offline mode" : "Online"}</span>
      </header>
      <nav aria-label="Primary navigation">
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
        <h1>{activeGroup}</h1>
      </main>
    </div>
  );
}
