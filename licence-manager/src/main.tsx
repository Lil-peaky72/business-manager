import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "../../src/ErrorBoundary";
import "../../src/styles.css";
import { TitleBar } from "../../src/TitleBar";
import { App } from "./App";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");
createRoot(root).render(<StrictMode><ErrorBoundary><TitleBar /><App /></ErrorBoundary></StrictMode>);
