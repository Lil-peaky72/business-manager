import { useRef, useState, type FormEvent } from "react";
import { CircleAlert, CircleCheck } from "lucide-react";
import type { ScreenProps } from "../access";
import { systemHealth, updateBusinessDetails, type BusinessDetails, type CostingMethod } from "../operations/api";
import { setCostingMethod } from "../system/api";
import { BackupPanel } from "../system/BackupPanel";
import { ComputersPanel } from "../system/ComputersPanel";
import { LicencePanel } from "../system/LicencePanel";
import { Field, FormError, Loaded, ModuleTabs, PageIntro, optionalOf, textOf, timeAgo, useLoad, useSubmit } from "../ui";
import { t } from "../i18n";

type Props = ScreenProps & { business: BusinessDetails; onSaved: () => Promise<void> };
const intros: Record<string, [string, string]> = {
  profile: [t("Business profile"), t("The details shown on your dashboard and on printed pages.")],
  cost: [t("Stock cost"), t("How the cost of goods sold and the value of stock are worked out.")],
  backup: [t("Backup & recovery"), t("So that a lost or broken computer does not mean lost records.")],
  computers: [t("Computers"), t("How this computer exchanges records with the other branches.")],
  licence: [t("Licence"), t("What this copy of the program is licensed for.")],
  health: [t("System health"), t("Whether your records agree with each other.")],
};

export function SettingsScreen({ tab, onSignedOut, ...props }: Props & { tab?: string | undefined; onSignedOut: (text: string) => void }) {
  const { isOwner: owner, inCharge } = props.access.me;
  const tabs = [{ id: "profile", label: t("Business profile") }, ...(owner ? [{ id: "cost", label: t("Stock cost") }] : []), ...(inCharge ? [{ id: "backup", label: t("Backup & recovery") }] : []), { id: "computers", label: owner ? t("Branches") : t("Computers") }, ...(inCharge ? [{ id: "licence", label: t("Licence") }] : []), { id: "health", label: t("System health") }];
  const [chosen, setChosen] = useState(tab ?? "profile");
  const current = tabs.some((item) => item.id === chosen) ? chosen : "profile";
  const [title, text] = current === "computers" && owner ? [t("Branches"), t("This computer, and the ones at your other branches.")] : intros[current]!;
  return <div className="module"><ModuleTabs label={t("Business settings")} tabs={tabs} current={current} onSelect={setChosen} />
    <section className="page-stack"><PageIntro title={title} subtitle={text} />
      {current === "profile" && <Profile {...props} />}
      {current === "cost" && <StockCost {...props} />}
      {current === "backup" && <BackupPanel owner={owner} notify={props.notify} onSignedOut={onSignedOut} />}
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
      notify(t("Business profile updated."));
    });
  }
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Details")}</h3><p>{readOnly ? t("Only the owner can change these.") : t("Only the business name is required.")}</p></div></div>
    <form className="employee-form" onSubmit={save}>
      <Field label={t("Business name")} error={errorFor("name")}><input name="name" required maxLength={160} readOnly={readOnly} defaultValue={business.name} /></Field>
      <Field label="TIN" error={errorFor("taxNumber")} hint={t("Shown on your profile and printed pages. It is not checked or sent anywhere.")}><input name="taxNumber" maxLength={40} readOnly={readOnly} defaultValue={business.taxNumber} /></Field>
      <Field label={t("Location")} error={errorFor("address")}><input name="address" maxLength={240} readOnly={readOnly} defaultValue={business.address} placeholder={t("e.g. Kariakoo, Dar es Salaam")} /></Field>
      <Field label={t("Phone")} error={errorFor("phone")}><input name="phone" maxLength={40} readOnly={readOnly} defaultValue={business.phone} placeholder="+255…" /></Field>
      <Field label={t("Email")} error={errorFor("email")}><input name="email" type="email" maxLength={254} readOnly={readOnly} defaultValue={business.email} /></Field>
      <Field label={t("Currency")} hint={t("Fixed when the business was created.")}><input value={business.currency} readOnly /></Field>
      <Field label={t("Time zone")} error={errorFor("timeZone")}><input name="timeZone" required readOnly={readOnly} defaultValue={business.timeZone} /></Field>
      <Field label={t("Language and region")} error={errorFor("locale")}><input name="locale" required readOnly={readOnly} defaultValue={business.locale} /></Field>
      <FormError failure={failure} shown={["name", "taxNumber", "address", "phone", "email", "timeZone", "locale"]} />
      {!readOnly && <div className="form-actions"><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save profile")}</button></div>}
    </form></div>;
}

const methods: [CostingMethod, string, string, string][] = [
  ["moving_average", t("Moving average"), t("Every delivery changes one average cost for the product. Steadier when prices move often."), t("10 bags at 100, then 10 at 200: each bag costs 150. Selling 8 costs 1,200.")],
  ["fifo", t("First in, first out (FIFO)"), t("The oldest stock is counted as sold first. Closer to what you paid for each delivery."), t("10 bags at 100, then 10 at 200: the first 10 sold cost 100 each. Selling 8 costs 800.")],
];
function StockCost({ business, notify, onSaved }: Props) {
  const [chosen, setChosen] = useState(business.costingMethod);
  const { busy, failure, submit } = useSubmit();
  const save = () => submit(async () => { await setCostingMethod(chosen); await onSaved(); notify((chosen === "fifo" ? t("Stock cost is now worked out by first in, first out.") : t("Stock cost is now worked out by moving average."))); });
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Choose a method")}</h3><p>{t("It changes the profit estimate and the value of stock in reports, for past periods too. It never changes prices, sales or what you owe.")}</p></div></div>
    <div className="method-choice" role="radiogroup" aria-label={t("Stock cost method")}>{methods.map(([id, name, text, example]) => <button key={id} type="button" role="radio" aria-checked={chosen === id} className={chosen === id ? "selected" : ""} onClick={() => setChosen(id)}><strong>{name}{business.costingMethod === id && <em>{t("In use")}</em>}</strong><span>{text}</span><small>{t("Example: {0}", example)}</small></button>)}</div>
    <p className="inline-note table-note">{t("Ask your accountant which one your business should use, and keep the same one during a year so periods can be compared. Each change is kept in the audit history.")}</p>
    <FormError failure={failure} /><div className="form-actions"><button className="button primary" disabled={busy || chosen === business.costingMethod} onClick={() => void save()}>{busy ? t("Saving…") : t("Use this method")}</button></div></div>;
}

const checkNames: Record<string, [string, string]> = {
  database_file: [t("Database file"), t("The encrypted file reads back without damage.")],
  linked_records: [t("Linked records"), t("Every record points to records that exist.")],
  stock_ledger: [t("Stock balances"), t("Stock on hand equals the sum of all movements.")],
  customer_balances: [t("Customer balances"), t("What customers owe equals sales less returns and payments.")],
  supplier_balances: [t("Supplier balances"), t("What you owe suppliers equals invoices less credits and payments.")],
  cash_ledger: [t("Cash and accounts"), t("Every payment and expense has its money movement.")],
  audit_history: [t("Audit history"), t("No event has been changed or removed.")],
};
function SystemHealth() {
  // The first look shows the daily check; the button makes a new one.
  const asked = useRef(false);
  const health = useLoad(() => systemHealth(asked.current), []);
  const again = () => { asked.current = true; void health.reload(); };
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Checks")}{" "}{health.data && <span className="count">{health.data.percent}%</span>}</h3><p>{health.data ? t("Checked {0}. This runs by itself once a day.", timeAgo(health.data.checkedAt).toLowerCase()) : t("Checking your data now")}</p></div><button className="button secondary" disabled={health.loading} onClick={again}>{health.loading ? t("Checking…") : t("Check now")}</button></div>
    <Loaded from={health}>{(data) => <><ul className="health-list">{data.checks.map((check) => { const [name, text] = checkNames[check.code] ?? [check.code, ""]; return <li key={check.code} className={check.ok ? "" : "bad"}>{check.ok ? <CircleCheck size={22} aria-hidden="true" /> : <CircleAlert size={22} aria-hidden="true" />}<div><strong>{name}</strong><small>{text}</small></div><b>{check.ok ? t("Passed") : t("Failed")}</b></li>; })}</ul>
      {data.checks.some((check) => !check.ok) && <p className="form-error" role="alert">{t("Stop recording new work. Restore your last good backup under Backup & recovery, or ask for help before you do anything else.")}</p>}</>}</Loaded></div>;
}
