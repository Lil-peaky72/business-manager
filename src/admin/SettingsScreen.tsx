import { useRef, useState, type FormEvent } from "react";
import { CircleAlert, CircleCheck } from "lucide-react";
import type { ScreenProps } from "../access";
import { systemHealth, updateBusinessDetails, type BusinessDetails, type CostingMethod } from "../operations/api";
import { setCostingMethod } from "../system/api";
import { BackupPanel } from "../system/BackupPanel";
import { ComputersPanel } from "../system/ComputersPanel";
import { LicencePanel } from "../system/LicencePanel";
import { Field, FormError, Loaded, ModuleTabs, PageIntro, optionalOf, textOf, timeAgo, useLoad, useSubmit } from "../ui";

type Props = ScreenProps & { business: BusinessDetails; onSaved: () => Promise<void> };
const intros: Record<string, [string, string]> = {
  profile: ["Business profile", "The details shown on your dashboard and on printed pages."],
  cost: ["Stock cost", "How the cost of goods sold and the value of stock are worked out."],
  backup: ["Backup & recovery", "So that a lost or broken computer does not mean lost records."],
  computers: ["Computers", "This computer, and the ones at your other branches."],
  licence: ["Licence", "What this copy of the program is licensed for."],
  health: ["System health", "Whether your records agree with each other."],
};

export function SettingsScreen({ tab, onSignedOut, ...props }: Props & { tab?: string | undefined; onSignedOut: (text: string) => void }) {
  const owner = props.access.me.isOwner;
  const tabs = [{ id: "profile", label: "Business profile" }, ...(owner ? [{ id: "cost", label: "Stock cost" }, { id: "backup", label: "Backup & recovery" }] : []), { id: "computers", label: "Computers" }, ...(owner ? [{ id: "licence", label: "Licence" }] : []), { id: "health", label: "System health" }];
  const [chosen, setChosen] = useState(tab ?? "profile");
  const current = tabs.some((item) => item.id === chosen) ? chosen : "profile";
  const [title, text] = intros[current]!;
  return <div className="module"><ModuleTabs label="Business settings" tabs={tabs} current={current} onSelect={setChosen} />
    <section className="page-stack"><PageIntro title={title} subtitle={text} />
      {current === "profile" && <Profile {...props} />}
      {current === "cost" && <StockCost {...props} />}
      {current === "backup" && <BackupPanel notify={props.notify} onSignedOut={onSignedOut} />}
      {current === "computers" && <ComputersPanel access={props.access} notify={props.notify} />}
      {current === "licence" && <LicencePanel notify={props.notify} />}
      {current === "health" && <SystemHealth />}
    </section></div>;
}

function Profile({ access, notify, business, onSaved }: Props) {
  const { busy, failure, submit, errorFor } = useSubmit();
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
  return <div className="panel"><div className="panel-heading"><div><h3>Details</h3><p>{readOnly ? "Only the owner can change these." : "Only the business name is required."}</p></div></div>
    <form className="employee-form" onSubmit={save}>
      <Field label="Business name" error={errorFor("name")}><input name="name" required maxLength={160} readOnly={readOnly} defaultValue={business.name} /></Field>
      <Field label="TIN" error={errorFor("taxNumber")} hint="Shown on your profile and printed pages. It is not checked or sent anywhere."><input name="taxNumber" maxLength={40} readOnly={readOnly} defaultValue={business.taxNumber} /></Field>
      <Field label="Location" error={errorFor("address")}><input name="address" maxLength={240} readOnly={readOnly} defaultValue={business.address} placeholder="e.g. Kariakoo, Dar es Salaam" /></Field>
      <Field label="Phone" error={errorFor("phone")}><input name="phone" maxLength={40} readOnly={readOnly} defaultValue={business.phone} placeholder="+255…" /></Field>
      <Field label="Email" error={errorFor("email")}><input name="email" type="email" maxLength={254} readOnly={readOnly} defaultValue={business.email} /></Field>
      <Field label="Currency" hint="Fixed when the business was created."><input value={business.currency} readOnly /></Field>
      <Field label="Time zone" error={errorFor("timeZone")}><input name="timeZone" required readOnly={readOnly} defaultValue={business.timeZone} /></Field>
      <Field label="Language and region" error={errorFor("locale")}><input name="locale" required readOnly={readOnly} defaultValue={business.locale} /></Field>
      <FormError failure={failure} shown={["name", "taxNumber", "address", "phone", "email", "timeZone", "locale"]} />
      {!readOnly && <div className="form-actions"><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save profile"}</button></div>}
    </form></div>;
}

const methods: [CostingMethod, string, string, string][] = [
  ["moving_average", "Moving average", "Every delivery changes one average cost for the product. Steadier when prices move often.", "10 bags at 100, then 10 at 200: each bag costs 150. Selling 8 costs 1,200."],
  ["fifo", "First in, first out (FIFO)", "The oldest stock is counted as sold first. Closer to what you paid for each delivery.", "10 bags at 100, then 10 at 200: the first 10 sold cost 100 each. Selling 8 costs 800."],
];
function StockCost({ business, notify, onSaved }: Props) {
  const [chosen, setChosen] = useState(business.costingMethod);
  const { busy, failure, submit } = useSubmit();
  const save = () => submit(async () => { await setCostingMethod(chosen); await onSaved(); notify(`Stock cost is now worked out by ${chosen === "fifo" ? "first in, first out" : "moving average"}.`); });
  return <div className="panel"><div className="panel-heading"><div><h3>Choose a method</h3><p>It changes the profit estimate and the value of stock in reports, for past periods too. It never changes prices, sales or what you owe.</p></div></div>
    <div className="method-choice" role="radiogroup" aria-label="Stock cost method">{methods.map(([id, name, text, example]) => <button key={id} type="button" role="radio" aria-checked={chosen === id} className={chosen === id ? "selected" : ""} onClick={() => setChosen(id)}><strong>{name}{business.costingMethod === id && <em>In use</em>}</strong><span>{text}</span><small>Example: {example}</small></button>)}</div>
    <p className="inline-note table-note">Ask your accountant which one your business should use, and keep the same one during a year so periods can be compared. Each change is kept in the audit history.</p>
    <FormError failure={failure} /><div className="form-actions"><button className="button primary" disabled={busy || chosen === business.costingMethod} onClick={() => void save()}>{busy ? "Saving…" : "Use this method"}</button></div></div>;
}

const checkNames: Record<string, [string, string]> = {
  database_file: ["Database file", "The encrypted file reads back without damage."],
  linked_records: ["Linked records", "Every record points to records that exist."],
  stock_ledger: ["Stock balances", "Stock on hand equals the sum of all movements."],
  customer_balances: ["Customer balances", "What customers owe equals sales less returns and payments."],
  supplier_balances: ["Supplier balances", "What you owe suppliers equals invoices less credits and payments."],
  cash_ledger: ["Cash and accounts", "Every payment and expense has its money movement."],
  audit_history: ["Audit history", "No event has been changed or removed."],
};
function SystemHealth() {
  // The first look shows the daily check; the button makes a new one.
  const asked = useRef(false);
  const health = useLoad(() => systemHealth(asked.current), []);
  const again = () => { asked.current = true; void health.reload(); };
  return <div className="panel"><div className="panel-heading"><div><h3>Checks {health.data && <span className="count">{health.data.percent}%</span>}</h3><p>{health.data ? `Checked ${timeAgo(health.data.checkedAt).toLowerCase()}. This runs by itself once a day.` : "Checking your data now"}</p></div><button className="button secondary" disabled={health.loading} onClick={again}>{health.loading ? "Checking…" : "Check now"}</button></div>
    <Loaded from={health}>{(data) => <><ul className="health-list">{data.checks.map((check) => { const [name, text] = checkNames[check.code] ?? [check.code, ""]; return <li key={check.code} className={check.ok ? "" : "bad"}>{check.ok ? <CircleCheck size={22} aria-hidden="true" /> : <CircleAlert size={22} aria-hidden="true" />}<div><strong>{name}</strong><small>{text}</small></div><b>{check.ok ? "Passed" : "Failed"}</b></li>; })}</ul>
      {data.checks.some((check) => !check.ok) && <p className="form-error" role="alert">Stop recording new work. Restore your last good backup under Backup & recovery, or ask for help before you do anything else.</p>}</>}</Loaded></div>;
}
