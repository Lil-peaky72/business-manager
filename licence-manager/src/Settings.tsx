import { useState } from "react";
import { NewPassword } from "../../src/auth/AuthLayout";
import { Field, FormError, Loaded, PageIntro, Pill, Segmented, rawOf, useLoad, useSubmit } from "../../src/ui";
import { changePassword, chooseFolder, saveCopy, saveSettings, settings, type Settings } from "./api";
import type { PageProps } from "./App";
import { CopyButton } from "./shared";

export function SettingsPage({ notify, send }: PageProps) {
  const loaded = useLoad(settings, []);
  return <section className="page-stack"><PageIntro title="Settings" subtitle="How approvals reach customers, and how your own key is kept safe." /><Loaded from={loaded}>{(data) => <>
    <Delivery key={JSON.stringify(data)} data={data} onSaved={async () => { await loaded.reload(); await send("Settings saved."); await loaded.reload(); }} />
    <div className="panel"><div className="panel-heading"><div><h3>Text to build into Business Manager</h3><p>Put this in <span className="code">src-tauri/resources/trust/licence-keys.json</span> before you build the version you give to customers. It holds no secret. Copy it again after you change anything above.</p></div><CopyButton text={data.buildText} label="Copy" onCopied={() => notify("Copied. Paste it into licence-keys.json and build the program.")} /></div><textarea className="long-text" aria-label="Text to build in" readOnly rows={4} value={data.buildText} onFocus={(event) => event.target.select()} /></div>
    <KeepSafe notify={notify} /><Password notify={notify} /></>}</Loaded></section>;
}

function Delivery({ data, onSaved }: { data: Settings; onSaved: () => Promise<void> }) {
  const [form, setForm] = useState({ contact: data.contact, phone: data.phone, trialDays: data.trialDays === null ? "" : String(data.trialDays), place: data.place, target: data.target, branch: data.branch || "main", address: data.place === "folder" ? data.address ?? "" : "", token: "" });
  const { busy, failure, submit, errorFor } = useSubmit();
  const set = (patch: Partial<typeof form>) => setForm((old) => ({ ...old, ...patch }));
  const save = () => submit(async () => { await saveSettings({ contact: form.contact, phone: form.phone, trialDays: form.trialDays ? Number(form.trialDays) : null, place: form.place, target: form.target, branch: form.branch, address: form.address, token: form.token || null }); await onSaved(); });
  return <div className="panel"><div className="panel-heading"><div><h3>How customers get approvals {data.waiting > 0 && <Pill tone="wait">{data.waiting} waiting to be sent</Pill>}</h3><p>By hand always works. Online, their program also looks by itself every few hours, so a renewal or a pause needs nothing from them.</p></div></div>
    <form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
      <Field label="Your contact, shown to customers" error={errorFor("contact")}><input maxLength={160} value={form.contact} onChange={(event) => set({ contact: event.target.value })} /></Field>
      <Field label="Your phone, with WhatsApp" error={errorFor("phone")} hint="Shown to customers for help, and when their trial ends. For example +255700000000."><input type="tel" maxLength={24} value={form.phone} onChange={(event) => set({ phone: event.target.value })} /></Field>
      <Field label="Days a new business may work before you approve it" error={errorFor("trialDays")} hint="Empty means for ever: then nobody has to ask you."><input type="number" min={1} max={366} value={form.trialDays} onChange={(event) => set({ trialDays: event.target.value })} /></Field>
      <div className="detail-wide"><p className="field-title">Send approvals</p><Segmented label="Send approvals" options={[["nowhere", "By hand only"], ["gitHub", "Through GitHub (free)"], ["folder", "Through a folder I publish"]]} value={form.place} onChange={(place) => set({ place, target: place === data.place ? data.target : "" })} /></div>
      {form.place === "gitHub" && <><Field label="Public repository" error={errorFor("target")} hint="Make a new one only for this, for example owner/licences."><input required value={form.target} placeholder="owner/licences" onChange={(event) => set({ target: event.target.value })} /></Field><Field label="Branch" error={errorFor("branch")}><input required value={form.branch} onChange={(event) => set({ branch: event.target.value })} /></Field>
        <div className="detail-wide"><Field label="Access token" error={errorFor("token")} hint={data.hasToken ? "One is saved. Leave this empty to keep it." : "On GitHub: Settings, Developer settings, Fine-grained tokens. Allow only this repository, with Contents: Read and write."}><input type="password" autoComplete="off" required={!data.hasToken} value={form.token} onChange={(event) => set({ token: event.target.value })} /></Field></div>
        <p className="inline-note">Files there are sealed and have meaningless names. Visitors can count them, but cannot see who your customers are or what a licence says.</p></>}
      {form.place === "folder" && <><Field label="Folder" error={errorFor("target")}><span className="with-button"><input required readOnly value={form.target} placeholder="No folder chosen" /><button type="button" className="button secondary" onClick={() => void submit(async () => { const chosen = await chooseFolder(); if (chosen) set({ target: chosen }); })}>Choose…</button></span></Field><Field label="Its address on the internet" error={errorFor("address")}><input required value={form.address} placeholder="https://" onChange={(event) => set({ address: event.target.value })} /></Field></>}
      <FormError failure={failure} shown={["contact", "phone", "trialDays", "target", "branch", "token", "address"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save"}</button></div></form></div>;
}

function KeepSafe({ notify }: { notify: (text: string) => void }) {
  const { busy, failure, submit } = useSubmit();
  const save = () => submit(async () => { const folder = await chooseFolder(); if (folder) notify(`Copy saved: ${await saveCopy(folder)}`); });
  return <div className="panel"><div className="panel-heading"><div><h3>Keep a copy</h3><p>If this computer is lost without a copy, you can never renew a customer again. The copy is locked with your password, so a USB drive is fine. Make a new one after you approve customers.</p></div><button className="button primary" disabled={busy} onClick={() => void save()}>{busy ? "Saving…" : "Save a copy…"}</button></div><FormError failure={failure} /></div>;
}
function Password({ notify }: { notify: (text: string) => void }) {
  const [round, setRound] = useState(0);
  const { busy, failure, submit, errorFor } = useSubmit();
  return <div className="panel"><div className="panel-heading"><div><h3>Change your password</h3><p>Your recovery code stays the same. Copies made before keep the earlier password.</p></div></div><form key={round} className="employee-form" onSubmit={(event) => { event.preventDefault(); const [current, next] = [rawOf(event, "current"), rawOf(event, "password")]; void submit(async () => { await changePassword(current, next); setRound(round + 1); notify("Password changed."); }); }}>
    <div className="detail-wide"><Field label="Current password" error={errorFor("current")}><input name="current" type="password" required autoComplete="current-password" /></Field></div><NewPassword label="New password" /><FormError failure={failure} shown={["current"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Changing…" : "Change password"}</button></div></form></div>;
}
