import { useState, type FormEvent } from "react";
import { Facts, Field, FormError, timeAgo, useSubmit } from "../ui";
import { chooseBackupFile, inspectBackup, restoreBackup, type BackupDetails } from "./api";

/** Opens a backup with its code, shows what is inside, and only then replaces anything. */
export function RestoreForm({ onDone }: { onDone: (text: string) => void }) {
  const [path, setPath] = useState("");
  const [code, setCode] = useState("");
  const [found, setFound] = useState<BackupDetails | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const pick = () => submit(async () => { const chosen = await chooseBackupFile(); if (chosen) { setPath(chosen); setFound(null); } });
  const open = (event: FormEvent) => { event.preventDefault(); void submit(async () => setFound(await inspectBackup(path, code))); };
  const restore = () => submit(async () => {
    const report = await restoreBackup(path, code);
    onDone(report.mustCatchUp ? "Backup restored. Sign in as the owner, then finish under Business Settings, Computers, before you sell." : "Backup restored. Sign in to continue.");
  });
  if (found) return <div className="form-stack">
    <Facts items={[["Business", found.businessName], ["Backup made", timeAgo(found.manifest.createdAt)], ["Holds work until", found.completeUntil ? timeAgo(found.completeUntil) : null], ["Sales", String(found.sales)], ["Products", String(found.products)], ["Customers", String(found.customers)]]} />
    <p className="inline-note warn">Anything recorded after this backup is not in it. {found.wasConnected ? "This computer was connected to your central service, which may hold the rest." : ""}</p>
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={() => setFound(null)}>Go back</button><button type="button" className="button primary" disabled={busy} onClick={() => void restore()}>{busy ? "Restoring, please wait…" : "Restore this backup"}</button></div></div>;
  return <form className="form-stack" onSubmit={open}>
    <Field label="Backup file"><span className="with-button"><input value={path} readOnly required placeholder="No file chosen" /><button type="button" className="button secondary" disabled={busy} onClick={() => void pick()}>Choose…</button></span></Field>
    <Field label="Recovery code" error={errorFor("code")} hint="From the paper you wrote when you set up backups."><input value={code} required autoComplete="off" spellCheck={false} onChange={(event) => setCode(event.target.value)} /></Field>
    <FormError failure={failure} shown={["code"]} />
    <div className="form-actions"><button className="button primary" disabled={busy || !path || !code.trim()}>{busy ? "Opening…" : "Open backup"}</button></div></form>;
}
