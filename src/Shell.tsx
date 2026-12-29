import { useState } from "react";
import { modules, type ModuleId } from "./navigation";

export function Shell({ appVersion }: { appVersion: string }) {
  const [activeId, setActiveId] = useState<ModuleId>("dashboard");
  const active = modules.find((m) => m.id === activeId) ?? modules[0];

  return (
    <div className="shell">
      <nav aria-label="Modules">
        <p className="product">Business Manager</p>
        <ul>
          {modules.map((m) => (
            <li key={m.id}>
              <button type="button" aria-current={m.id === activeId ? "page" : undefined} onClick={() => setActiveId(m.id)}>
                {m.name}
              </button>
            </li>
          ))}
        </ul>
        <p className="version">Version {appVersion}</p>
      </nav>
      <header>
        <h1>{active.name}</h1>
        <p className="status ok" role="status">
          Local database ready
        </p>
      </header>
      <main>
        <h2>Not available yet</h2>
        <p>This module will cover: {active.areas}</p>
      </main>
    </div>
  );
}
