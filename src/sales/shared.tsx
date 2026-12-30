import { useState, type FormEvent } from "react";
import { newRequestId } from "../operations/api";
import { Field, FormError, FormPanel, Pill, RecordPicker, optionalOf, textOf, useSubmit, type Tone } from "../ui";
import { listCustomers, type Customer, type Method, type SaleSummary, type Tender } from "./api";
import { t } from "../i18n";

export const methods: [Method, string][] = [["cash", t("Cash")], ["mobile_money", t("Mobile money")], ["bank", t("Bank")]];
export const methodName = (method: string) => methods.find(([id]) => id === method)?.[1] ?? method;

export type TenderDraft = { method: Method; reference: string; repeated: boolean };
export const cashTender: TenderDraft = { method: "cash", reference: "", repeated: false };
export const tenderOf = (draft: TenderDraft): Tender => ({ method: draft.method, reference: draft.reference.trim() || null, allowRepeatedReference: draft.repeated });

/** How money is paid. The confirmation appears only once a repeated reference was refused. */
export function TenderFields({ value, onChange, askRepeated = false, error }: { value: TenderDraft; onChange: (value: TenderDraft) => void; askRepeated?: boolean; error?: string | undefined }) {
  return <>
    <Field label={t("Method")}><select value={value.method} onChange={(event) => onChange({ ...value, method: event.target.value as Method })}>{methods.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></Field>
    <Field label={value.method === "cash" ? t("Reference (optional)") : t("Transaction reference")} error={error}><input value={value.reference} maxLength={80} onChange={(event) => onChange({ ...value, reference: event.target.value, repeated: false })} /></Field>
    {askRepeated && <label className="check-row"><input type="checkbox" checked={value.repeated} onChange={(event) => onChange({ ...value, repeated: event.target.checked })} />{" "}{t("This is a different payment with the same reference")}</label>}
  </>;
}
export const isRepeated = (failure: { code: string; message: string } | null) => failure?.code === "conflict" && failure.message.startsWith("Reference ");

const states: Record<string, [Tone, string]> = { unpaid: ["bad", t("Unpaid")], part_paid: ["wait", t("Part paid")], paid: ["good", t("Paid")] };
export function SaleState({ sale }: { sale: SaleSummary }) {
  if (sale.status === "draft") return <Pill tone="wait">{t("Draft")}</Pill>;
  if (sale.status === "discarded") return <Pill tone="plain">{t("Discarded")}</Pill>;
  const [tone, label] = states[sale.paymentState ?? "paid"] ?? ["plain", ""];
  return <><Pill tone={tone}>{label}</Pill>{sale.returnState !== "none" && <small>{sale.returnState === "full" ? t("Fully returned") : t("Part returned")}</small>}</>;
}

const labelOf = (customer: Customer) => (customer.phone ? `${customer.name} · ${customer.phone}` : customer.name);
const findCustomers = async (search: string) => (await listCustomers({ search, status: "active", limit: 20 })).items;
/** Empty means a walk-in customer. */
export function CustomerPicker({ value, onChange }: { value: Customer | null; onChange: (customer: Customer | null) => void }) {
  return <RecordPicker label={t("Customer")} value={value} onChange={onChange} search={findCustomers} labelOf={labelOf} placeholder={t("Walk-in customer")} hint={t("Choose a name from the list, or clear this for a walk-in customer.")} />;
}

/** What was already owed on the day the business began with this program. */
export function OpeningForm({ today, currency, branches, text, askDue = false, onClose, save }: { today: string; currency: string; branches: { id: string; name: string }[]; text: string; askDue?: boolean; onClose: () => void; save: (requestId: string, input: { branchId: string; amount: string; owedSince: string; note: string | null }, dueDate: string | null) => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  function record(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(() => save(requestId, { branchId: textOf(data, "branchId") || (branches[0]?.id ?? ""), amount: textOf(data, "amount"), owedSince: textOf(data, "owedSince"), note: optionalOf(data, "note") }, optionalOf(data, "dueDate")));
  }
  return <FormPanel title={t("Add opening debt")} text={text} onClose={onClose}><form className="employee-form" onSubmit={record}>
    {branches.length > 1 && <Field label={t("Branch")}><select name="branchId">{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={t("Amount owed ({0})", currency)} error={errorFor("amount")}><input name="amount" inputMode="decimal" required autoFocus /></Field>
    <Field label={t("Owed since")} error={errorFor("owedSince")} hint={t("So reports show how old the debt is.")}><input name="owedSince" type="date" required max={today} defaultValue={today} /></Field>
    {askDue && <Field label={t("Pay before (optional)")} error={errorFor("dueDate")}><input name="dueDate" type="date" /></Field>}
    <Field label={t("Note (optional)")} error={errorFor("note")}><input name="note" maxLength={240} placeholder={t("For example: from the old book, page 12")} /></Field>
    <FormError failure={failure} shown={["amount", "owedSince", "dueDate", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Record debt")}</button></div>
  </form></FormPanel>;
}
