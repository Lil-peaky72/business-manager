import { createRoot } from "react-dom/client";
import { RecoveryFixture } from "./RecoveryFixture";

createRoot(document.getElementById("root")!).render(
  <RecoveryFixture
    code="MISSING_DATABASE"
    detail="QA fixture. No database is connected."
    onRestoreBackup={() => {}}
    onRetryStartup={() => {}}
  />
);
