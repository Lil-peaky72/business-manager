import { useEffect, useId, useState } from "react";
import { Field, Pill, useLoad, type Tone } from "../ui";
import { listCustomers, type Customer, type Method, type SaleSummary, type Tender } from "./api";

export const methods: [Method, string][] = [["cash", "Cash"], ["mobile_money", "Mobile money"], ["bank", "Bank"]];
export const methodName = (method: string) => methods.find(([id]) => id === method)?.[1] ?? method;

export type TenderDraft = { method: Method; reference: string; repeated: boolean };
export const cashTender: TenderDraft = { method: "cash", reference: "", repeated: false };
export const tenderOf = (draft: TenderDraft): Tender => ({ method: draft.method, reference: draft.reference.trim() || null, allowRepeatedReference: draft.repeated });

/** How money is paid. The confirmation appears only once a repeated reference was refused. */
export function TenderFields({ value, onChange, askRepeated = false, error }: { value: TenderDraft; onChange: (value: TenderDraft) => void; askRepeated?: boolean; error?: string | undefined }) {
  return <>
    <Field label="Method"><select value={value.method} onChange={(event) => onChange({ ...value, method: event.target.value as Method })}>{methods.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></Field>
    <Field label={value.method === "cash" ? "Reference (optional)" : "Transaction reference"} error={error}><input value={value.reference} maxLength={80} onChange={(event) => onChange({ ...value, reference: event.target.value, repeated: false })} /></Field>
    {askRepeated && <label className="check-row"><input type="checkbox" checked={value.repeated} onChange={(event) => onChange({ ...value, repeated: event.target.checked })} /> This is a different payment with the same reference</label>}
  </>;
}
export const isRepeated = (failure: { code: string; message: string } | null) => failure?.code === "conflict" && failure.message.startsWith("Reference ");

const states: Record<string, [Tone, string]> = { unpaid: ["bad", "Unpaid"], part_paid: ["wait", "Part paid"], paid: ["good", "Paid"] };
export function SaleState({ sale }: { sale: SaleSummary }) {
  if (sale.status === "draft") return <Pill tone="wait">Draft</Pill>;
  if (sale.status === "discarded") return <Pill tone="plain">Discarded</Pill>;
  const [tone, label] = states[sale.paymentState ?? "paid"] ?? ["plain", ""];
  return <><Pill tone={tone}>{label}</Pill>{sale.returnState !== "none" && <small>{sale.returnState === "full" ? "Fully returned" : "Part returned"}</small>}</>;
}

const labelOf = (customer: Customer) => (customer.phone ? `${customer.name} · ${customer.phone}` : customer.name);
/** Searches as you type. Empty means a walk-in customer. */
export function CustomerPicker({ value, onChange }: { value: Customer | null; onChange: (customer: Customer | null) => void }) {
  const list = useId();
  const [text, setText] = useState(value ? labelOf(value) : "");
  const term = text.split(" · ")[0]?.trim() ?? "";
  const found = useLoad(() => listCustomers({ search: term, status: "active", limit: 20 }), [term]);
  const options = found.data?.items ?? [];
  const match = options.find((customer) => labelOf(customer).toLowerCase() === text.trim().toLowerCase()) ?? null;
  // The answer can arrive after the last keystroke, so the choice follows the match, not the typing.
  useEffect(() => { if (text.trim() && match && match.id !== value?.id) onChange(match); }, [text, match?.id]);
  return <><input aria-label="Customer" list={list} value={text} placeholder="Walk-in customer" autoComplete="off" onChange={(event) => { setText(event.target.value); if (value) onChange(null); }} />
    <datalist id={list}>{options.map((customer) => <option key={customer.id} value={labelOf(customer)} />)}</datalist>
    {text.trim() && !value && !match && found.data && !found.loading && <small className="field-hint">Choose a name from the list, or clear this for a walk-in customer.</small>}</>;
}
