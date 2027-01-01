import { useState, type FormEvent } from "react";
import { CircleAlert, CircleCheck, FolderOpen } from "lucide-react";
import { ConfirmDialog, Dialog, Field, FormError, Loaded, Pill, timeAgo, useLoad, useSubmit, type Ask } from "../ui";
import { backUpNow, backupStatus, changeDatabaseKey, chooseFolder, confirmRecoveryCode, exportAllRecords, newRecoveryCode, setBackupSettings, type BackupStatus } from "./api";
import { RestoreForm } from "./RestoreForm";
import { t } from "../i18n";
import { onPhone, shareFile } from "../phone";

const size = (bytes: number) => (bytes < 1_000_000 ? t("{0} KB", Math.max(1, Math.round(bytes / 1000))) : t("{0} MB", (bytes / 1_000_000).toFixed(1)));

const pathOf = (file: { folder: string; fileName: string }) => `${file.folder}/${file.fileName}`;

/** Backup and recovery, for the owner. `onSignedOut` follows anything that ends the session. */
export function BackupPanel({ owner, notify, onSignedOut }: { owner: boolean; notify: (text: string) => void; onSignedOut: (text: string) => void }) {
  const status = useLoad(backupStatus, []);
  const [restoring, setRestoring] = useState(false);
  const [making, setMaking] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  const { busy, failure, submit } = useSubmit();
  const now = () => submit(async () => { const file = await backUpNow(); await status.reload(); if (onPhone) await shareFile(pathOf(file)); notify(t("Backup saved: {0}.", file.fileName)); });
  return <><Loaded from={status}>{(data) => {
    const last = data.backups.find((row) => row.found);
    const ready = data.codeConfirmedAt !== null && data.settings !== null;
    return <>
      <div className={`panel state-panel ${ready && last && !data.overdue ? "good" : "warn"}`}>{ready && last && !data.overdue ? <CircleCheck size={38} aria-hidden="true" /> : <CircleAlert size={38} aria-hidden="true" />}
        <div><h3>{!data.codeConfirmedAt ? t("Your records are not backed up") : !data.settings ? t("Choose where backups go") : !last ? t("Make the first backup") : data.overdue ? t("A backup is overdue") : t("Your records are backed up")}</h3>
          <p>{!data.codeConfirmedAt ? t("If this computer is lost or stolen, everything on it is lost. Two short steps prevent that.") : onPhone ? (last ? t("Last backup {0}. Keep a copy outside this phone.", timeAgo(last.createdAt).toLowerCase()) : t("After each backup, send a copy to WhatsApp, Drive or email.")) : last ? t("Last backup {0}, in {1}", timeAgo(last.createdAt).toLowerCase(), last.folder) : t("Use a USB drive or another disk, not this computer's own disk.")}</p></div>
        {ready && <button className="button primary" disabled={busy} onClick={() => void now()}>{busy ? t("Backing up…") : t("Back up now")}</button>}</div>
      <FormError failure={failure} />
      <div className="panel"><div className="panel-heading"><div><h3>{t("Step 1: Recovery code")}{" "}{data.codeConfirmedAt && <Pill tone="good">{t("Ready")}</Pill>}</h3><p>{t("Opens your backups on any computer, and lets you in if you forget your password. Nobody else has it, including us.")}</p></div>
        <button className={data.codeConfirmedAt ? "button secondary" : "button primary"} onClick={() => setMaking(true)}>{data.codeConfirmedAt ? t("Make a new code") : t("Make my recovery code")}</button></div></div>
      {data.codeConfirmedAt && <Schedule key={JSON.stringify(data.settings)} status={data} onSaved={async () => { await status.reload(); notify(t("Backup settings saved.")); }} />}
      {data.backups.length > 0 && <div className="panel"><div className="panel-heading"><div><h3>{t("Backups made")}</h3><p>{t("Every file is locked with your recovery code")}</p></div></div><div className="table-wrap"><table><thead><tr><th>{t("File")}</th><th>{t("Made")}</th><th className="number">{t("Size")}</th><th>{t("State")}</th></tr></thead><tbody>{data.backups.map((row) => <tr key={row.id}><td><strong>{row.fileName}</strong>{!onPhone && <small>{row.folder}</small>}</td><td>{timeAgo(row.createdAt)}<small>{row.automatic ? t("By itself") : t("By you")}</small></td><td className="number">{size(row.sizeBytes)}</td><td><Pill tone={row.found ? "good" : "bad"}>{row.found ? t("In place") : t("Not found")}</Pill>{!row.currentCode && <small>{t("Needs your earlier code")}</small>}</td>{onPhone && row.found && <td className="row-actions"><button type="button" className="table-action" disabled={busy} onClick={() => void submit(() => shareFile(pathOf(row)))}>{t("Send a copy")}</button></td>}</tr>)}</tbody></table></div></div>}
      {owner && <Download notify={notify} />}
      <div className="panel"><div className="panel-heading"><div><h3>{t("Restore a backup")}</h3><p>{t("Replaces everything on this computer with what the backup holds. A copy of what is here now is kept.")}</p></div><button className="button secondary" onClick={() => setRestoring(!restoring)}>{restoring ? t("Cancel") : t("Restore…")}</button></div>
        {restoring && <RestoreForm onDone={(text) => onSignedOut(text)} />}</div>
      <div className="panel"><div className="panel-heading"><div><h3>{t("Change the key that locks this database")}</h3><p>{t("Do this if you think someone copied the files from this computer. Backups are not affected.")}</p></div><button className="button secondary" onClick={() => setAsk({ title: t("Change the database key?"), text: t("Everyone is signed out. Your records stay as they are. Do not switch the computer off while it works."), confirm: t("Change key"), reason: "none", run: async () => { await changeDatabaseKey(); onSignedOut(t("The database key was changed. Sign in again.")); } })}>{t("Change key")}</button></div></div>
      {making && <CodeDialog replaces={data.codeConfirmedAt !== null} onClose={() => setMaking(false)} onReady={async () => { setMaking(false); await status.reload(); notify(t("Recovery code ready. Keep the paper away from this computer.")); }} />}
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
    if (onPhone) { await shareFile(pathOf({ folder: done.folder, fileName: "All records.xlsx" })); notify(t("Your information is ready. The file is not locked, so keep it safe.")); return; }
    notify(t("Saved in {0}. Open “All records” there in Excel. The files are not locked, so keep them safe.", done.folder));
  });
  const button = <button type="button" className={bare ? "button primary" : "button secondary"} disabled={busy} onClick={() => void save()}><FolderOpen size={16} aria-hidden="true" /> {busy ? t("Saving…") : t("Download my information")}</button>;
  if (bare) return <>{button}<FormError failure={failure} /></>;
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Download all your information")}</h3><p>{onPhone ? t("One Excel file with a sheet for products, customers, sales, payments and the rest. You choose where it goes: WhatsApp, Drive, email or another app.") : t("One Excel file with a sheet for products, customers, sales, payments and the rest. A complete copy for another program is saved beside it.")}</p></div>{button}</div><FormError failure={failure} /></div>;
}

function Schedule({ status, onSaved }: { status: BackupStatus; onSaved: () => Promise<void> }) {
  const saved = status.settings;
  const [folder, setFolder] = useState(saved?.folder ?? "");
  const [everyDays, setEveryDays] = useState(saved ? String(saved.everyDays ?? "") : "1");
  const [keepLast, setKeepLast] = useState(saved ? String(saved.keepLast ?? "") : "30");
  const { busy, failure, submit, errorFor } = useSubmit();
  const pick = () => submit(async () => { const chosen = await chooseFolder(); if (chosen) setFolder(chosen); });
  const save = (event: FormEvent) => { event.preventDefault(); void submit(async () => { await setBackupSettings({ folder: folder || (await chooseFolder()) || "", everyDays: everyDays ? Number(everyDays) : null, keepLast: keepLast ? Number(keepLast) : null }); await onSaved(); }); };
  return <div className="panel"><div className="panel-heading"><div><h3>{onPhone ? t("Step 2: How often") : t("Step 2: Where and how often")}{" "}{saved && <Pill tone="good">{t("Set")}</Pill>}</h3><p>{onPhone ? t("Backups are made inside this phone, and are lost together with it. So send a copy to WhatsApp, Drive or email as often as you can.") : t("Use a USB drive, a second disk or a shared folder. A backup on this computer's own disk is lost together with it.")}</p></div></div><form className="employee-form" onSubmit={save}>
    {!onPhone && <div className="detail-wide"><Field label={t("Backup folder")} error={errorFor("folder")}><span className="with-button"><input value={folder} readOnly required placeholder={t("No folder chosen")} /><button type="button" className="button secondary" disabled={busy} onClick={() => void pick()}>{t("Choose…")}</button></span></Field></div>}
    <Field label={t("Back up by itself")} error={errorFor("everyDays")}><select value={everyDays} onChange={(event) => setEveryDays(event.target.value)}><option value="1">{t("Every day")}</option><option value="2">{t("Every 2 days")}</option><option value="7">{t("Every week")}</option><option value="">{t("Only when I ask")}</option></select></Field>
    <Field label={t("Keep")} error={errorFor("keepLast")}><select value={keepLast} onChange={(event) => setKeepLast(event.target.value)}><option value="7">{t("The last 7")}</option><option value="30">{t("The last 30")}</option><option value="90">{t("The last 90")}</option><option value="">{t("All of them")}</option></select></Field>
    {!onPhone && status.sameDrive && saved?.folder === folder && <p className="inline-note warn">{t("This folder is on the same drive as your records. If the drive fails, both are lost. A USB drive is safer.")}</p>}
    <FormError failure={failure} shown={["folder", "everyDays", "keepLast"]} />
    <div className="form-actions"><button className="button primary" disabled={busy || (!folder && !onPhone)}>{busy ? t("Working…") : t("Save backup settings")}</button></div>
  </form></div>;
}

function CodeDialog({ replaces, onClose, onReady }: { replaces: boolean; onClose: () => void; onReady: () => Promise<void> }) {
  const [made, setMade] = useState<{ id: string; code: string } | null>(null);
  const [written, setWritten] = useState(false);
  const [typed, setTyped] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  const start = () => submit(async () => setMade(await newRecoveryCode()));
  const confirm = (event: FormEvent) => { event.preventDefault(); void submit(async () => { await confirmRecoveryCode(made!.id, typed); await onReady(); }); };
  return <Dialog label={t("Recovery code")} className="wide" onClose={busy ? undefined : onClose}>
    {!made ? <div className="form-stack"><div><h3>{replaces ? t("Make a new recovery code?") : t("Your recovery code")}</h3><p>{replaces ? t("New backups will use the new code. Backups you already have still need the earlier one, so keep both.") : t("You will see it once. Have paper and a pen ready. Without this code, nobody can open your backups, not even us.")}</p></div><FormError failure={failure} /><div className="form-actions"><button className="button secondary" onClick={onClose}>{t("Go back")}</button><button className="button primary" disabled={busy} onClick={() => void start()}>{busy ? t("Making it…") : t("Show my code")}</button></div></div>
      : !written ? <div className="form-stack"><div><h3>{t("Write this down now")}</h3><p>{t("Copy every group onto paper, and keep the paper away from this computer. It is not shown again.")}</p></div><p className="recovery-code" aria-label={t("Recovery code")}>{made.code.split("-").map((group, index) => <span key={index}>{group}</span>)}</p><div className="form-actions"><button className="button secondary" onClick={onClose}>{t("Stop")}</button><button className="button primary" onClick={() => setWritten(true)}>{t("I have written it down")}</button></div></div>
        : <form className="form-stack" onSubmit={confirm}><div><h3>{t("Type it back from your paper")}</h3><p>{t("This proves that what you wrote is right. Capital letters and dashes do not matter.")}</p></div><Field label={t("Recovery code")} error={errorFor("code")}><input value={typed} required autoFocus autoComplete="off" spellCheck={false} onChange={(event) => setTyped(event.target.value)} /></Field><FormError failure={failure} shown={["code"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={() => setWritten(false)}>{t("Show it again")}</button><button className="button primary" disabled={busy}>{busy ? t("Checking…") : t("Finish")}</button></div></form>}
  </Dialog>;
}
