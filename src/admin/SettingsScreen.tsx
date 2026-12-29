import type { FormEvent } from "react";
import { CircleAlert, CircleCheck } from "lucide-react";
import type { ScreenProps } from "../access";
import { systemHealth, updateBusinessDetails, type BusinessDetails } from "../operations/api";
import { Field, FormError, Loaded, PageIntro, optionalOf, textOf, timeAgo, useLoad, useSubmit } from "../ui";

const checkNames: Record<string, [string, string]> = {
  database_file: ["Database file", "The encrypted file reads back without damage."],
  linked_records: ["Linked records", "Every record points to records that exist."],
  stock_ledger: ["Stock balances", "Stock on hand equals the sum of all movements."],
  customer_balances: ["Customer balances", "What customers owe equals sales less returns and payments."],
  supplier_balances: ["Supplier balances", "What you owe suppliers equals invoices less credits and payments."],
  cash_ledger: ["Cash and accounts", "Every payment and expense has its money movement."],
  audit_history: ["Audit history", "No event has been changed or removed."],
};

export function SettingsScreen({ access, notify, business, onSaved }: ScreenProps & { business: BusinessDetails; onSaved: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const health = useLoad(systemHealth, []);
  const readOnly = !access.me.isOwner;
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => {
      await updateBusinessDetails({ name: textOf(data, "name"), timeZone: textOf(data, "timeZone"), locale: textOf(data, "locale"), taxNumber: optionalOf(data, "taxNumber"), address: optionalOf(data, "address"), phone: optionalOf(data, "phone"), email: optionalOf(data, "email") });
      await onSaved();
      notify("Business profile updated.");
    });
  }
  return <section className="page-stack">
    <PageIntro title="Business Settings" subtitle="The details shown on your dashboard, and the state of your data." />
    <div className="panel"><div className="panel-heading"><div><h3>Business profile</h3><p>{readOnly ? "Only the owner can change these." : "Only the business name is required."}</p></div></div>
      <form className="employee-form" onSubmit={save}>
        <Field label="Business name" error={errorFor("name")}><input name="name" required maxLength={160} readOnly={readOnly} defaultValue={business.name} /></Field>
        <Field label="TIN" error={errorFor("taxNumber")} hint="Shown on your profile only. It is not checked or sent anywhere."><input name="taxNumber" maxLength={40} readOnly={readOnly} defaultValue={business.taxNumber} /></Field>
        <Field label="Location" error={errorFor("address")}><input name="address" maxLength={240} readOnly={readOnly} defaultValue={business.address} placeholder="e.g. Kariakoo, Dar es Salaam" /></Field>
        <Field label="Phone" error={errorFor("phone")}><input name="phone" maxLength={40} readOnly={readOnly} defaultValue={business.phone} placeholder="+255…" /></Field>
        <Field label="Email" error={errorFor("email")}><input name="email" type="email" maxLength={254} readOnly={readOnly} defaultValue={business.email} /></Field>
        <Field label="Currency" hint="Fixed when the business was created."><input value={business.currency} readOnly /></Field>
        <Field label="Time zone" error={errorFor("timeZone")}><input name="timeZone" required readOnly={readOnly} defaultValue={business.timeZone} /></Field>
        <Field label="Language and region" error={errorFor("locale")}><input name="locale" required readOnly={readOnly} defaultValue={business.locale} /></Field>
        <FormError failure={failure} shown={["name", "taxNumber", "address", "phone", "email", "timeZone", "locale"]} />
        {!readOnly && <div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save profile"}</button></div>}
      </form></div>
    <div className="panel"><div className="panel-heading"><div><h3>System health {health.data && <span className="count">{health.data.percent}%</span>}</h3><p>{health.data ? `Checked ${timeAgo(health.data.checkedAt).toLowerCase()}` : "Checking your data now"}</p></div><button className="button secondary" disabled={health.loading} onClick={() => void health.reload()}>{health.loading ? "Checking…" : "Check again"}</button></div>
      <Loaded from={health}>{(data) => <><ul className="health-list">{data.checks.map((check) => { const [name, text] = checkNames[check.code] ?? [check.code, ""]; return <li key={check.code} className={check.ok ? "" : "bad"}>{check.ok ? <CircleCheck size={22} aria-hidden="true" /> : <CircleAlert size={22} aria-hidden="true" />}<div><strong>{name}</strong><small>{text}</small></div><b>{check.ok ? "Passed" : "Failed"}</b></li>; })}</ul>
        {data.checks.some((check) => !check.ok) && <p className="form-error" role="alert">Stop recording new work, close the app, and copy business.db and database.key somewhere safe before doing anything else.</p>}</>}</Loaded></div>
  </section>;
}
