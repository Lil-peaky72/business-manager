import { useCallback, useEffect, useState, type ReactNode } from "react";
import { appStartup, type StartupReport } from "./commands";
import { Shell } from "./Shell";
import { errorAdvice, stepNames } from "./startupMessages";
import { RestoreForm } from "./system/RestoreForm";
import { UpdateBar } from "./system/updates";
import { TitleBar } from "./TitleBar";
import { t } from "./i18n";

type State =
  | { phase: "starting" }
  | { phase: "unreachable" }
  | { phase: "done"; report: StartupReport };

/** The window has no system frame, so its buttons are there in every state. */
export function App(props: { start?: typeof appStartup }) {
  return <><TitleBar /><Startup {...props} /></>;
}

function Startup({ start = appStartup }: { start?: typeof appStartup }) {
  const [state, setState] = useState<State>({ phase: "starting" });
  const [attempt, setAttempt] = useState(0);
  const retry = useCallback(() => {
    setState({ phase: "starting" });
    setAttempt((n) => n + 1);
  }, []);

  useEffect(() => {
    let current = true;
    start().then(
      (report) => current && setState({ phase: "done", report }),
      (error: unknown) => {
        console.error("startup command failed", error);
        if (current) setState({ phase: "unreachable" });
      },
    );
    return () => {
      current = false;
    };
  }, [start, attempt]);

  if (state.phase === "starting") {
    return (
      <main className="notice" aria-busy="true">
        <h1>{t("Business Manager")}</h1>
        <p role="status">{t("Starting. Checking local data on this computer…")}</p>
      </main>
    );
  }
  if (state.phase === "unreachable") {
    return (
      <Failure title={t("The application service did not respond")} retry={retry}>
        <p>{t("Close Business Manager and open it again. It must run as the desktop application.")}</p>
      </Failure>
    );
  }
  const { report } = state;
  if (report.outcome === "failed") {
    return (
      <Failure title={t("Business Manager could not start")} retry={retry}>
        <p>{errorAdvice[report.code]}</p>
        <dl>
          <dt>{t("Stopped while")}</dt>
          <dd>{stepNames[report.step]}</dd>
          <dt>{t("Error code")}</dt>
          <dd>{report.code}</dd>
        </dl>
        {restorable.has(report.code) && <Restore retry={retry} />}
      </Failure>
    );
  }
  return <Shell appVersion={report.appVersion} />;
}

/** The records here cannot be used, but a backup may still open. */
const restorable = new Set(["open_failed", "key_unavailable", "integrity_failed", "migration_failed"]);
function Restore({ retry }: { retry: () => void }) {
  return <details className="help-answer"><summary>{t("I have a backup and my recovery code")}</summary><p>{t("Restoring replaces the records on this computer. A copy of the damaged files is kept beside them.")}</p><RestoreForm onDone={retry} /></details>;
}

function Failure({ title, retry, children }: { title: string; retry: () => void; children: ReactNode }) {
  return (
    <main className="notice">
      <UpdateBar />
      <div role="alert">
        <h1>{title}</h1>
        {children}
      </div>
      <button type="button" onClick={retry}>{t("Try again")}</button>
    </main>
  );
}
