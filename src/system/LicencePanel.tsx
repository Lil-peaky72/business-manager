import { useState, type FormEvent } from "react";
import { Facts, Field, FormError, Loaded, Pill, longDate, useLoad, useSubmit, type Tone } from "../ui";
import { importLicence, licenceRequest, licenceStatus, type LicenceStatus } from "./api";

const states: Record<LicenceStatus["state"], [Tone, string, string]> = {
  none: ["plain", "No licence", "Nothing is switched off. Your vendor can send you a licence text to paste here."],
  valid: ["good", "Active", "Everything works."],
  refresh_due: ["wait", "Renew soon", "Everything works. Ask your vendor for a new licence text."],
  grace: ["wait", "Ended, still working", "Ask your vendor for a new licence text before the closing date."],
  expired: ["bad", "Ended", "Your records are safe and can still be downloaded. A new licence opens the program again."],
  suspended: ["bad", "Paused by the vendor", "Your records are safe and can still be downloaded. Speak to your vendor."],
  revoked: ["bad", "Withdrawn by the vendor", "Your records are safe and can still be downloaded. Speak to your vendor."],
  not_started: ["wait", "Not started yet", "It begins on a later date."],
  other_computer: ["wait", "For another computer", "Send your vendor the request below to add this computer."],
};
const limitNames: Record<string, string> = { branches: "branches", computers: "computers", users: "people who sign in" };

export function LicencePanel({ notify, onChanged }: { notify: (text: string) => void; onChanged?: () => void }) {
  const status = useLoad(licenceStatus, []);
  const [text, setText] = useState("");
  const [request, setRequest] = useState<string | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = (event: FormEvent) => { event.preventDefault(); void submit(async () => { const now = await importLicence(text.trim()); setText(""); await status.reload(); notify(`Licence saved: ${states[now.state][1].toLowerCase()}.`); onChanged?.(); }); };
  const show = () => submit(async () => setRequest(await licenceRequest()));
  const copy = () => submit(async () => { await navigator.clipboard.writeText(request ?? ""); notify("Request copied. Send it to your vendor."); });
  return <Loaded from={status}>{(data) => {
    const [tone, name, meaning] = states[data.state];
    const share = (key: "branches" | "computers" | "users") => `${data.usage[key]} of ${data.limits?.[key] ?? "any number"}`;
    return <>
      <div className="panel"><div className="panel-heading"><div><h3>Licence <Pill tone={tone}>{name}</Pill></h3><p>{meaning}</p></div></div>
        {data.licenceId && <Facts items={[["Edition", data.edition], ["Ends", data.endsOn ? longDate(data.endsOn) : "Never"], ["Program closes", data.closesOn && longDate(data.closesOn)], ["Branches", share("branches")], ["Computers", share("computers")], ["People who sign in", share("users")]]} />}
        {data.overLimit.length > 0 && <p className="inline-note warn table-note">You use more {data.overLimit.map((key) => limitNames[key] ?? key).join(" and ")} than the licence covers. Nothing is switched off; ask your vendor to update it.</p>}
        {data.clockSetBack && <p className="inline-note warn table-note">This computer's date is earlier than it was before. Correct the date in Windows.</p>}
        <p className="inline-note table-note">The licence is checked on this computer. Your vendor receives nothing from it and cannot see your records.</p></div>
      <div className="panel"><div className="panel-heading"><div><h3>Ask for a licence</h3><p>Send this text to your vendor by any means. It holds your business name and this computer's number, and no records.</p></div>{!request && <button className="button secondary" disabled={busy} onClick={() => void show()}>Show request</button>}</div>
        {request && <div className="form-stack"><textarea className="long-text" aria-label="Licence request" readOnly rows={5} value={request} onFocus={(event) => event.target.select()} /><div className="form-actions"><button className="button secondary" onClick={() => void copy()}>Copy</button></div></div>}</div>
      <div className="panel"><div className="panel-heading"><div><h3>Enter a licence</h3><p>Paste the whole text your vendor sent you.</p></div></div>
        {data.canImport ? <form className="form-stack" onSubmit={save}><Field label="Licence text" error={errorFor("licence")}><textarea className="long-text" rows={5} required value={text} spellCheck={false} onChange={(event) => setText(event.target.value)} /></Field><FormError failure={failure} shown={["licence"]} /><div className="form-actions"><button className="button primary" disabled={busy || !text.trim()}>{busy ? "Checking…" : "Save licence"}</button></div></form>
          : <><p className="inline-note">This version of the program was made without licensing, so no licence is needed.</p><FormError failure={failure} /></>}</div>
    </>;
  }}</Loaded>;
}
