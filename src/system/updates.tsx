/** New versions of the program: a line that says one is ready, and a window that installs it. */
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { Download } from "lucide-react";
import { language, t } from "../i18n";
import { onPhone } from "../phone";
import { Dialog, FormError, useSubmit } from "../ui";

export type UpdateState = {
  current: string; found: { version: string; notes: string; notesSw: string | null } | null;
  stage: "idle" | "downloading" | "copying" | "installing"; percent: number | null;
};
const updateState = () => invoke<UpdateState>("update_state");
const lookForUpdate = () => invoke<UpdateState>("look_for_update");
/** Does not come back when it works: the program closes and opens again. On a phone it opens the download. */
const installUpdate = () => invoke<void>("install_update");

const LATER = "update.later";
const later = (version: string) => `${version} ${new Date().toDateString()}`;
function isPostponed(version: string) { try { return localStorage.getItem(LATER) === later(version); } catch { return false; } }

/** Rust looks for new versions; this only asks what it found. */
function useUpdate() {
  const [state, setState] = useState<UpdateState | null>(null);
  const read = useCallback(() => updateState().then(setState, () => {}), []);
  const busy = state !== null && state.stage !== "idle";
  useEffect(() => { void read(); const timer = setInterval(() => void read(), busy ? 700 : 30_000); return () => clearInterval(timer); }, [read, busy]);
  return { state, read };
}

const WANTED = "update-wanted";
/** Shown wherever someone may be, also when the program cannot open the records: a new version may repair that. */
export function UpdateBar() {
  const { state, read } = useUpdate();
  const [open, setOpen] = useState(false);
  const [, setHidden] = useState(0);
  useEffect(() => { const show = () => { void read(); setOpen(true); }; window.addEventListener(WANTED, show); return () => window.removeEventListener(WANTED, show); }, [read]);
  const found = state?.found;
  if (!state || !found) return null;
  const busy = state.stage !== "idle";
  const postpone = () => { try { localStorage.setItem(LATER, later(found.version)); } catch { /* it is asked again */ } setHidden((n) => n + 1); };
  return <>
    {(busy || !isPostponed(found.version)) && <div className="notice-bar update-bar" role="status"><span><Download size={17} aria-hidden="true" /> {busy ? stageText(state) : t("Version {0} of Business Manager is ready.", found.version)}</span>{!busy && <span className="update-actions">
      <button type="button" className="button secondary" onClick={postpone}>{t("Later")}</button><button type="button" className="button primary" onClick={() => setOpen(true)}>{t("Update now")}</button></span>}</div>}
    {open && <UpdateDialog state={state} onStart={read} onClose={() => setOpen(false)} />}
  </>;
}

function UpdateDialog({ state, onStart, onClose }: { state: UpdateState; onStart: () => Promise<void>; onClose: () => void }) {
  const { busy: asked, failure, submit } = useSubmit();
  const found = state.found!;
  const busy = asked || state.stage !== "idle";
  const start = () => submit(async () => { const done = installUpdate(); void onStart(); try { await done; if (onPhone) onClose(); } finally { await onStart(); } });
  const title = t("Version {0} is ready", found.version);
  const notes = (language === "sw" && found.notesSw) || found.notes;
  return <Dialog label={title} className="wide" onClose={busy ? undefined : onClose}><div className="form-stack">
    <div><h3>{title}</h3><p>{onPhone ? t("Your phone downloads the new version. When it is done, open the file and press Install. Your records stay, and a copy of them is made first.") : t("The program closes for about a minute and opens again by itself. Finish what you are typing first. Before anything changes, a copy of your records is kept on this computer.")}</p></div>
    {notes && <div className="update-notes"><strong>{t("What is new")}</strong><p>{notes}</p></div>}
    {busy && <div className="update-progress" role="status"><progress max={100} {...(state.stage === "downloading" && state.percent !== null ? { value: state.percent } : {})} aria-label={title} /><span>{stageText(state)}</span></div>}
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={onClose}>{t("Not now")}</button><button type="button" className="button primary" disabled={busy} onClick={() => void start()}>{busy ? t("Updating…") : t("Update now")}</button></div>
  </div></Dialog>;
}
function stageText({ stage, percent }: UpdateState): string {
  if (stage === "copying") return t("Copying your records…");
  if (stage === "installing") return t("Installing. The program closes now and opens again by itself.");
  return percent === null ? t("Downloading…") : t("Downloading… {0}%", percent);
}

/** Under Help, for someone who does not want to wait. */
export function UpdatePanel({ appVersion }: { appVersion: string }) {
  const { busy, failure, submit } = useSubmit();
  const [newest, setNewest] = useState(false);
  const look = () => submit(async () => { setNewest(false); const { found } = await lookForUpdate(); if (found) window.dispatchEvent(new Event(WANTED)); else setNewest(true); });
  return <div className="panel"><div className="panel-heading"><div><h3>{t("New versions")}</h3><p>{t("You have version {0}. The program looks for new ones by itself when there is internet, and installs them only when you say so.", appVersion)}</p></div><button className="button secondary" disabled={busy} onClick={() => void look()}>{busy ? t("Checking…") : t("Check now")}</button></div>
    {newest && <p className="inline-note" role="status">{t("You have the newest version.")}</p>}<FormError failure={failure} /></div>;
}
