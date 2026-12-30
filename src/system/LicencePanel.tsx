import { useState, type FormEvent } from "react";
import { Facts, Field, FormError, Loaded, Pill, longDate, useLoad, useSubmit, type Tone } from "../ui";
import { fetchLicence, importLicence, licenceRequest, licenceStatus, supportContact, type LicenceStatus } from "./api";
import { t } from "../i18n";

const states: Record<LicenceStatus["state"], [Tone, string, string]> = {
  none: ["plain", t("No licence"), t("Nothing is switched off. This version of the program does not ask for a licence.")],
  valid: ["good", t("Active"), t("Everything works.")],
  refresh_due: ["wait", t("Renew soon"), t("Everything works. Ask your vendor for a new licence text.")],
  grace: ["wait", t("Ended, still working"), t("Ask your vendor for a new licence text before the closing date.")],
  expired: ["bad", t("Ended"), t("Your records are safe and can still be downloaded. A new licence opens the program again.")],
  suspended: ["bad", t("Paused by the vendor"), t("Your records are safe and can still be downloaded. Speak to your vendor.")],
  revoked: ["bad", t("Withdrawn by the vendor"), t("Your records are safe and can still be downloaded. Speak to your vendor.")],
  not_started: ["wait", t("Not started yet"), t("It begins on a later date.")],
  needs_internet: ["bad", t("Waiting for the internet"), t("Connect this computer to the internet, then press “Check for my licence”. The program opens again at once.")],
  other_computer: ["wait", t("For another computer"), t("Send your vendor the request below to add this computer.")],
};
const limitNames: Record<string, string> = { branches: t("branches"), computers: t("computers"), users: t("people who sign in") };

export function LicencePanel({ notify }: { notify: (text: string) => void }) {
  const status = useLoad(licenceStatus, []);
  const told = useLoad(supportContact, []);
  const [text, setText] = useState("");
  const [request, setRequest] = useState<string | null>(null);
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = (event: FormEvent) => { event.preventDefault(); void submit(async () => { const now = await importLicence(text.trim()); setText(""); await status.reload(); notify(t("Licence saved: {0}.", states[now.state][1].toLowerCase())); window.dispatchEvent(new Event("licence-changed")); }); };
  const check = () => submit(async () => { const now = await fetchLicence(); await status.reload(); notify(t("Checked: {0}.", states[now.state][1].toLowerCase())); window.dispatchEvent(new Event("licence-changed")); });
  const show = () => submit(async () => setRequest(await licenceRequest()));
  const copy = () => submit(async () => { await navigator.clipboard.writeText(request ?? ""); notify(t("Request copied. Send it to your vendor.")); });
  return <Loaded from={status}>{(data) => {
    const [tone, name, meaning] = !data.trial ? states[data.state]
      : data.closed ? ["bad", t("Trial ended"), t("Your records are safe and can still be downloaded. Ask your vendor to approve this business.")] as const
      : ["wait", t("Trial"), t("Everything works until {0}. Ask your vendor to approve this business before then.", longDate(data.closesOn ?? ""))] as const;
    const share = (key: "branches" | "computers" | "users") => t("{0} of {1}", data.usage[key], data.limits?.[key] ?? t("any number"));
    return <>
      <div className="panel"><div className="panel-heading"><div><h3>{t("Licence")}{" "}<Pill tone={tone}>{name}</Pill></h3><p>{meaning}</p></div>{data.canFetch && <button className="button primary" disabled={busy} onClick={() => void check()}>{busy ? t("Checking…") : t("Check for my licence")}</button>}</div>
        {data.message && <p className="vendor-message"><strong>{t("Message from your vendor")}</strong>{data.message}</p>}
        {data.licenceId && <Facts items={[[t("Edition"), data.edition], [t("Ends"), data.endsOn ? longDate(data.endsOn) : t("Never")], [t("Program closes"), data.closesOn && longDate(data.closesOn)], [t("Go online by"), data.connectBy && longDate(data.connectBy)], [t("Branches"), share("branches")], [t("Computers"), share("computers")], [t("People who sign in"), share("users")]]} />}
        {data.overLimit.length > 0 && <p className="inline-note warn table-note">{t("You use more")}{" "}{data.overLimit.map((key) => limitNames[key] ?? key).join(t(" and "))}{" "}{t("than the licence covers. Nothing is switched off; ask your vendor to update it.")}</p>}
        {data.clockSetBack && <p className="inline-note warn table-note">{t("This computer's date is earlier than it was before. Correct the date in Windows.")}</p>}
        <p className="inline-note table-note">{told.data?.vendorIsTold ? t("The licence is checked on this computer, and a few times a day the program looks whether your vendor approved or changed it. Your vendor is told your business name, this computer's number and the version of the program: when you start, when a trial ends and once a week. Your vendor cannot see your records.") : data.canFetch ? t("The licence is checked on this computer. It also looks by itself, a few times a day, whether your vendor approved or changed it. Your vendor receives nothing from this computer and cannot see your records.") : t("The licence is checked on this computer. Your vendor receives nothing from this computer and cannot see your records.")}</p>
        <FormError failure={failure} shown={["licence"]} /></div>
      <div className="panel"><div className="panel-heading"><div><h3>{t("Ask for a licence")}</h3><p>{t("Send this text to your vendor")}{data.contact ? <>{" "}{t("at")}{" "}<strong className="selectable">{data.contact}</strong></> : ""}{t(", by WhatsApp or email. It holds your business name and this computer's number, and no records.")}</p></div>{!request && <button className="button secondary" disabled={busy} onClick={() => void show()}>{t("Show request")}</button>}</div>
        {request && <div className="form-stack"><textarea className="long-text" aria-label={t("Licence request")} readOnly rows={5} value={request} onFocus={(event) => event.target.select()} /><div className="form-actions"><button className="button secondary" onClick={() => void copy()}>{t("Copy")}</button></div></div>}</div>
      <div className="panel"><div className="panel-heading"><div><h3>{t("Enter a licence by hand")}</h3><p>{data.canFetch ? t("Only needed without internet. Paste the whole text your vendor sent you.") : t("Paste the whole text your vendor sent you.")}</p></div></div>
        {data.canImport ? <form className="form-stack" onSubmit={save}><Field label={t("Licence text")} error={errorFor("licence")}><textarea className="long-text" rows={5} required value={text} spellCheck={false} onChange={(event) => setText(event.target.value)} /></Field><div className="form-actions"><button className="button primary" disabled={busy || !text.trim()}>{busy ? t("Checking…") : t("Save licence")}</button></div></form>
          : <p className="inline-note">{t("This version of the program was made without licensing, so no licence is needed.")}</p>}</div>
    </>;
  }}</Loaded>;
}
