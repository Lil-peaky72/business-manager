import { useState, type FormEvent } from "react";
import { Facts, Field, FormError, timeAgo, useSubmit } from "../ui";
import { chooseBackupFile, inspectBackup, restoreBackup, type BackupDetails } from "./api";
import { t } from "../i18n";
import { onPhone } from "../phone";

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
    onDone(report.mustCatchUp ? t("Backup restored. Sign in as the owner, then finish under Business Settings, Computers, before you sell.") : t("Backup restored. Sign in to continue."));
  });
  if (found) return <div className="form-stack">
    <Facts items={[[t("Business"), found.businessName], [t("Backup made"), timeAgo(found.manifest.createdAt)], [t("Holds work until"), found.completeUntil ? timeAgo(found.completeUntil) : null], [t("Sales"), String(found.sales)], [t("Products"), String(found.products)], [t("Customers"), String(found.customers)]]} />
    <p className="inline-note warn">{found.wasConnected ? t("Anything recorded after this backup is not in it. This computer was connected to your central service, which may hold the rest.") : t("Anything recorded after this backup is not in it.")}</p>
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" disabled={busy} onClick={() => setFound(null)}>{t("Go back")}</button><button type="button" className="button primary" disabled={busy} onClick={() => void restore()}>{busy ? t("Restoring, please wait…") : t("Restore this backup")}</button></div></div>;
  return <form className="form-stack" onSubmit={open}>
    <Field label={t("Backup file")}><span className="with-button"><input value={onPhone ? path.slice(path.lastIndexOf("/") + 1) : path} readOnly required placeholder={t("No file chosen")} /><button type="button" className="button secondary" disabled={busy} onClick={() => void pick()}>{t("Choose…")}</button></span></Field>
    <Field label={t("Recovery code")} error={errorFor("code")} hint={t("From the paper you wrote when you set up backups.")}><input value={code} required autoComplete="off" spellCheck={false} onChange={(event) => setCode(event.target.value)} /></Field>
    <FormError failure={failure} shown={["code"]} />
    <div className="form-actions"><button className="button primary" disabled={busy || !path || !code.trim()}>{busy ? t("Opening…") : t("Open backup")}</button></div></form>;
}
