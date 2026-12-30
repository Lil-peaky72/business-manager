import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { ErrorBoundary } from "./ErrorBoundary";
import { speakValidation } from "./validation";
import { onPhone, watchTables } from "./phone";
import "./styles.css";
import "./phone.css";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

speakValidation();
if (onPhone) document.documentElement.classList.add("phone");
watchTables();
createRoot(root).render(
  <StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </StrictMode>,
);
