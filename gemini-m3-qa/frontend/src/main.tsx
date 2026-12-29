import React from "react";
import ReactDOM from "react-dom/client";
import { QaShellFixture } from "./QaShellFixture";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <QaShellFixture status="ready" />
  </React.StrictMode>
);
