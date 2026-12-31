import { useState, type FormEvent } from "react";
import { Copy } from "lucide-react";
import { t, tx } from "../i18n";
import { Field, FormError, textOf, useSubmit } from "../ui";
import { connectService } from "./api";
import { addressFrom, SERVICE_NAME } from "./invitation";
import database from "../../server/supabase/1-database.sql?raw";
import program from "../../server/supabase/2-function.ts?raw";

const ASK_CODE = "select bm_center.setup_code();";
/** Connects this computer, with the steps for whoever has no central service yet. */
export function CenterSetup({ onDone, notify }: { onDone: () => Promise<void>; notify: (text: string) => void }) {
  const [guide, setGuide] = useState(false);
  const { busy, failure, submit, errorFor } = useSubmit();
  const save = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); const data = new FormData(event.currentTarget); void submit(async () => { await connectService(addressFrom(textOf(data, "serverUrl")), textOf(data, "code")); await onDone(); }); };
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify(t("Copied.")), () => notify(t("It could not be copied. Try again.")));
  const button = (text: string, label: string) => <button type="button" className="button secondary" onClick={() => copy(text)}><Copy size={16} aria-hidden="true" /> {label}</button>;
  return <>
    <div className="panel"><div className="panel-heading"><div><h3>{t("Connect to your central service")}</h3><p>{t("It passes records between your branches. You own and control it, and your vendor has no access to it.")}</p></div>{!guide && <button type="button" className="button secondary" onClick={() => setGuide(true)}>{t("I have none yet")}</button>}</div>
      {guide && <ol className="steps">
        <li><div><strong>{t("Make a free account at supabase.com")}</strong><p>{t("Use your own email, because the account will hold your records. Then press “New project”, choose a region in Europe, and wait until it is ready.")}</p></div></li>
        <li><div><strong>{t("Prepare the database")}</strong><p>{tx("Copy this text. In Supabase open {0}, paste it, and press {1}.", <b>SQL Editor</b>, <b>Run</b>)}</p>{button(database, t("Copy the first text"))}</div></li>
        <li><div><strong>{t("Add the service")}</strong><p>{tx("Copy this text. Open {0}, then {1}, then {2}. Delete what is there, paste the text, write {3} as the name, and press {4}.", <b>Edge Functions</b>, <b>Deploy a new function</b>, <b>Via Editor</b>, <b className="selectable">{SERVICE_NAME}</b>, <b>Deploy function</b>)}</p>{button(program, t("Copy the second text"))}</div></li>
        <li><div><strong>{t("Open it for your computers")}</strong><p>{tx("On the page of the function open {0} or {1}, switch off {2}, and save. Every computer still proves who it is.", <b>Details</b>, <b>Settings</b>, <b>Verify JWT with legacy secret</b>)}</p></div></li>
        <li><div><strong>{t("Get the set-up code")}</strong><p>{tx("Open the address of the function once in your browser. Then go back to {0}, run the text below, and copy the code that starts with BM1.", <b>SQL Editor</b>)}</p>{button(ASK_CODE, t("Copy the text for a code"))}</div></li>
      </ol>}
      <form className="employee-form" onSubmit={save}>
        <Field label={t("Address")} error={errorFor("serverUrl")} hint={t("With Supabase, the address of your project is enough.")}><input name="serverUrl" required placeholder="https://" autoComplete="off" spellCheck={false} /></Field><Field label={t("Set-up code")} error={errorFor("code")} hint={t("Made on your central service. It works once.")}><input name="code" required autoComplete="off" spellCheck={false} /></Field>
        <FormError failure={failure} shown={["serverUrl", "code"]} /><div className="form-actions"><button className="button primary" disabled={busy}>{busy ? t("Connecting…") : t("Connect")}</button></div></form></div>
  </>;
}
