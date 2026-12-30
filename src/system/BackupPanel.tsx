import { useState, type FormEvent } from "react";
import { CircleAlert, CircleCheck, FolderOpen } from "lucide-react";
import { ConfirmDialog, Dialog, Field, FormError, Loaded, Pill, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { backUpNow, backupStatus, changeDatabaseKey, chooseFolder, confirmRecoveryCode, exportAllRecords, newRecoveryCode, setBackupSettings, type BackupStatus } from "./api";
import { RestoreForm } from "./RestoreForm";

const size = (bytes: number) => (bytes < 1_000_000 ? `${Math.max(1, Math.round(bytes / 1000))} KB` : `${(bytes / 1_000_000).toFixed(1)} MB`);

/** Backup and recovery, for the owner. `onSignedOut` follows anything that ends the session. */
export function BackupPanel({ notify, onSignedOut }: { notify: (text: string) => void; onSignedOut: (text: string) => void }) {
  const status = useLoad(backupStatus, []);
  const [restoring, setRestoring] = useState(false);
  const [making, setMaking] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const { busy, failure, submit } = useSubmit();
  const now = () => submit(async () => { const file = await backUpNow(); await status.reload(); notify(`Backup saved: ${file.fileName}.`); });
  return <><Loaded from={status}>{(data) => {
    const last = data.backups.find((row) => row.found);
    const ready = data.codeConfirmedAt !== null && data.settings !== null;
    return <>
      <div className={`panel state-panel ${ready && last && !data.overdue ? "good" : "warn"}`}>{ready && last && !data.overdue ? <CircleCheck size={38} aria-hidden="true" /> : <CircleAlert size={38} aria-hidden="true" />}
        <div><h3>{!data.codeConfirmedAt ? "Your records are not backed up" : !data.settings ? "Choose where backups go" : !last ? "Make the first backup" : data.overdue ? "A backup is overdue" : "Your records are backed up"}</h3>
          <p>{!data.codeConfirmedAt ? "If this computer is lost or stolen, everything on it is lost. Two short steps prevent that." : last ? `Last backup ${timeAgo(last.createdAt).toLowerCase()}, in ${last.folder}` : "Use a USB drive or another disk, not this computer's own disk."}</p></div>
        {ready && <button className="button primary" disabled={busy} onClick={() => void now()}>{busy ? "Backing up…" : "Back up now"}</button>}</div>
      <FormError failure={failure} />
      <div className="panel"><div className="panel-heading"><div><h3>Step 1: Recovery code {data.codeConfirmedAt && <Pill tone="good">Ready</Pill>}</h3><p>Opens your backups on any computer, and lets you in if you forget your password. Nobody else has it, including us.</p></div>
        <button className={data.codeConfirmedAt ? "button secondary" : "button primary"} onClick={() => setMaking(true)}>{data.codeConfirmedAt ? "Make a new code" : "Make my recovery code"}</button></div></div>
      {data.codeConfirmedAt && <Schedule key={JSON.stringify(data.settings)} status={data} onSaved={async () => { await status.reload(); notify("Backup settings saved."); }} />}
      {data.backups.length > 0 && <div className="panel"><div className="panel-heading"><div><h3>Backups made</h3><p>Every file is locked with your recovery code</p></div></div><div className="table-wrap"><table><thead><tr><th>File</th><th>Made</th><th className="number">Size</th><th>State</th></tr></thead><tbody>{data.backups.map((row) => <tr key={row.id}><td><strong>{row.fileName}</strong><small>{row.folder}</small></td><td>{timeAgo(row.createdAt)}<small>{row.automatic ? "By itself" : "By you"}</small></td><td className="number">{size(row.sizeBytes)}</td><td><Pill tone={row.found ? "good" : "bad"}>{row.found ? "In place" : "Not found"}</Pill>{!row.currentCode && <small>Needs your earlier code</small>}</td></tr>)}</tbody></table></div></div>}
      <Download notify={notify} />
      <div className="panel"><div className="panel-heading"><div><h3>Restore a backup</h3><p>Replaces everything on this computer with what the backup holds. A copy of what is here now is kept.</p></div><button className="button secondary" onClick={() => setRestoring(!restoring)}>{restoring ? "Cancel" : "Restore…"}</button></div>
        {restoring && <RestoreForm onDone={(text) => onSignedOut(text)} />}</div>
      <div className="panel"><div className="panel-heading"><div><h3>Change the key that locks this database</h3><p>Do this if you think someone copied the files from this computer. Backups are not affected.</p></div><button className="button secondary" onClick={() => setAsk({ title: "Change the database key?", text: "Everyone is signed out. Your records stay as they are. Do not switch the computer off while it works.", confirm: "Change key", reason: "none", run: async () => { await changeDatabaseKey(); onSignedOut("The database key was changed. Sign in again."); } })}>Change key</button></div></div>
      {making && <CodeDialog replaces={data.codeConfirmedAt !== null} onClose={() => setMaking(false)} onReady={async () => { setMaking(false); await status.reload(); notify("Recovery code ready. Keep the paper away from this computer."); }} />}
    </>;
  }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</>;
}

/** Saves every record as files that open in Excel. Also offered when the licence ends. */
export function Download({ notify, bare = false }: { notify: (text: string) => void; bare?: boolean }) {
  const { busy, failure, submit } = useSubmit();
  const save = () => submit(async () => {
    const folder = await chooseFolder();
    if (!folder) return;
    const done = await exportAllRecords(folder);
    notify(`Saved in ${done.folder}. Open “All records” there in Excel. The files are not locked, so keep them safe.`);
  });
  const button = <button type="button" className={bare ? "button primary" : "button secondary"} disabled={busy} onClick={() => void save()}><FolderOpen size={16} aria-hidden="true" /> {busy ? "Saving…" : "Download my information"}</button>;
  if (bare) return <>{button}<FormError failure={failure} /></>;
  return <div className="panel"><div className="panel-heading"><div><h3>Download all your information</h3><p>One Excel file with a sheet for products, customers, sales, payments and the rest. A complete copy for another program is saved beside it.</p></div>{button}</div><FormError failure={failure} /></div>;
}

function Schedule({ status, onSaved }: { status: BackupStatus; onSaved: () => Promise<void> }) {
  const saved = status.settings;
  const [folder, setFolder] = useState(saved?.folder ?? "");
  const [everyDays, setEveryDays] = useState(saved ? String(saved.everyDays ?? "") : "1");
  const [keepLast, setKeepLast] = useState(saved ? String(saved.keepLast ?? "") : "30");
  const { busy, failure, submit, errorFor } = useSubmit();
  const pick = () => submit(async () => { const chosen = await chooseFolder(); if (chosen) setFolder(chosen); });
  const save = (event: FormEvent) => { event.preventDefault(); void submit(async () => { await setBackupSettings({ folder, everyDays: everyDays ? Number(everyDays) : null, keepLast: keepLast ? Number(keepLast) : null }); await onSaved(); }); };
  return <div className="panel"><div className="panel-heading"><div><h3>Step 2: Where and how often {saved && <Pill tone="good">Set</Pill>}</h3><p>Use a USB drive, a second disk or a shared folder. A backup on this computer's own disk is lost together with it.</p></div></div><form className="employee-form" onSubmit={save}>
    <div className="detail-wide"><Field label="Backup folder" error={errorFor("folder")}><span className="with-button"><input value={folder} readOnly required placeholder="No folder chosen" /><button type="button" className="button secondary" disabled={busy} onClick={() => void pick()}>Choose…</button></span></Field></div>
    <Field label="Back up by itself" error={errorFor("everyDays")}><select value={everyDays} onChange={(event) => setEveryDays(event.target.value)}><option value="1">Every day</option><option value="2">Every 2 days</option><option value="7">Every week</option><option value="">Only when I ask</option></select></Field>
    <Field label="Keep" error={errorFor("keepLast")}><select value={keepLast} onChange={(event) => setKeepLast(event.target.value)}><option value="7">The last 7</option><option value="30">The last 30</option><option value="90">The last 90</option><option value="">All of them</option></select></Field>
    {status.sameDrive && saved?.folder === folder && <p className="inline-note warn">This folder is on the same drive as your records. If the drive fails, both are lost. A USB drive is safer.</p>}
    <FormError failure={failure} shown={["folder", "everyDays", "keepLast"]} />
    <div className="form-actions"><button className="button primary" disabled={busy || !folder}>{busy ? "Working…" : "Save backup settings"}</button></div>
  </form></div>;
}

function CodeDialog({ replaces, onClose, onReady }: { replaces: boolean; onClose: () => void; onReady: () => Promise<void> }) {
  const [made, setMade] = useState<{ id: string; code: string } | null>(null);
  const [written, setWritten] = useState(false);
  const [typed, setTyped] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  const start = () => submit(async () => setMade(await newRecoveryCode()));
  const confirm = (event: FormEvent) => { event.preventDefault(); void submit(async () => { await confirmRecoveryCode(made!.id, typed); await onReady(); }); };
  return <Dialog label="Recovery code" className="wide" onClose={busy ? undefined : onClose}>
    {!made ? <div className="form-stack"><div><h3>{replaces ? "Make a new recovery code?" : "Your recovery code"}</h3><p>{replaces ? "New backups will use the new code. Backups you already have still need the earlier one, so keep both." : "You will see it once. Have paper and a pen ready. Without this code, nobody can open your backups, not even us."}</p></div><FormError failure={failure} /><div className="form-actions"><button className="button secondary" onClick={onClose}>Go back</button><button className="button primary" disabled={busy} onClick={() => void start()}>{busy ? "Making it…" : "Show my code"}</button></div></div>
      : !written ? <div className="form-stack"><div><h3>Write this down now</h3><p>Copy every group onto paper, and keep the paper away from this computer. It is not shown again.</p></div><p className="recovery-code" aria-label="Recovery code">{made.code.split("-").map((group, index) => <span key={index}>{group}</span>)}</p><div className="form-actions"><button className="button secondary" onClick={onClose}>Stop</button><button className="button primary" onClick={() => setWritten(true)}>I have written it down</button></div></div>
        : <form className="form-stack" onSubmit={confirm}><div><h3>Type it back from your paper</h3><p>This proves that what you wrote is right. Capital letters and dashes do not matter.</p></div><Field label="Recovery code" error={errorFor("code")}><input value={typed} required autoFocus autoComplete="off" spellCheck={false} onChange={(event) => setTyped(event.target.value)} /></Field><FormError failure={failure} shown={["code"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={() => setWritten(false)}>Show it again</button><button className="button primary" disabled={busy}>{busy ? "Checking…" : "Finish"}</button></div></form>}
  </Dialog>;
}
