import { useState } from "react";
import { Field, Pill, RecordPicker, useLoad, type Tone } from "../ui";
import { listAccounts, type Account } from "../money/api";
import type { ProductOption } from "../operations/api";
import { ProductPicker } from "../operations/ProductPicker";
import { cashTender, TenderFields, tenderOf, type TenderDraft } from "../sales/shared";
import type { Tender } from "../sales/api";
import { listSuppliers, type Invoice, type Order, type Supplier } from "./api";
import { t, word } from "../i18n";

const labelOf = (supplier: Supplier) => (supplier.phone ? `${supplier.name} · ${supplier.phone}` : supplier.name);
const findSuppliers = async (search: string) => (await listSuppliers({ search, status: "active", limit: 20 })).items;
export function SupplierPicker({ value, onChange }: { value: Supplier | null; onChange: (supplier: Supplier | null) => void }) {
  return <RecordPicker label={t("Supplier")} value={value} onChange={onChange} search={findSuppliers} labelOf={labelOf} placeholder={t("Type the supplier's name…")} hint={t("Choose a supplier from the list.")} />;
}

const orderStates: Record<Order["status"], [Tone, string]> = { draft: ["wait", t("Draft")], approved: ["good", t("Approved")], closed: ["plain", t("Closed")], cancelled: ["bad", t("Cancelled")] };
export function OrderState({ order }: { order: Order }) {
  if (order.status === "approved" && order.receivedState === "complete") return <Pill tone="good">{t("All received")}</Pill>;
  if (order.status === "approved" && order.receivedState === "partial") return <Pill tone="wait">{t("Part received")}</Pill>;
  const [tone, label] = orderStates[order.status];
  return <Pill tone={tone}>{label}</Pill>;
}
export function InvoiceState({ invoice }: { invoice: Invoice }) {
  if (invoice.paymentState === "reversed") return <Pill tone="plain">{t("Reversed")}</Pill>;
  if (invoice.paymentState === "paid") return <Pill tone="good">{t("Paid")}</Pill>;
  if (invoice.isOverdue) return <Pill tone="bad">{t("Overdue")}</Pill>;
  return <Pill tone="wait">{invoice.paymentState === "part_paid" ? t("Part paid") : t("Unpaid")}</Pill>;
}

export type BuyLine = { key: number; product: ProductOption | null; unitId: string; quantity: string; damaged: string; cost: string; note: string };
export const blankLine = (key: number): BuyLine => ({ key, product: null, unitId: "", quantity: "", damaged: "", cost: "", note: "" });
export const buying = (product: ProductOption) => product.units.filter((unit) => unit.forPurchase);
const chosenUnit = (product: ProductOption) => buying(product)[0]?.id ?? "";
export const isFilled = (line: BuyLine) => line.product !== null && line.unitId !== "" && line.quantity.trim() !== "";
export const isStarted = (line: BuyLine) => line.product !== null || line.quantity.trim() !== "" || line.cost.trim() !== "";

/** Lines of products bought: used for orders, and for deliveries without an order. */
export function BuyLines({ lines, onChange, products, currency, seesCost, delivery = false }: { lines: BuyLine[]; onChange: (lines: BuyLine[]) => void; products: ProductOption[]; currency: string; seesCost: boolean; delivery?: boolean }) {
  const change = (key: number, patch: Partial<BuyLine>) => onChange(lines.map((line) => (line.key === key ? { ...line, ...patch } : line)));
  return <div className="line-editor">{lines.map((line, index) => {
    const units = line.product ? buying(line.product) : [];
    const label = (name: string) => t("{0}, line {1}", name, index + 1);
    return <fieldset key={line.key} className="line-row"><legend>{t("Line {0}", index + 1)}</legend>
      <Field label={t("Product")}><ProductPicker label={label(t("Product"))} options={products} value={line.product} onChange={(product) => change(line.key, { product, unitId: product ? chosenUnit(product) : "" })} /></Field>
      <Field label={delivery ? t("Good") : t("Quantity")}><input aria-label={label(delivery ? t("Good") : t("Quantity"))} inputMode="decimal" value={line.quantity} onChange={(event) => change(line.key, { quantity: event.target.value })} /></Field>
      {delivery && <Field label={t("Damaged")}><input aria-label={label(t("Damaged"))} inputMode="decimal" placeholder="0" value={line.damaged} onChange={(event) => change(line.key, { damaged: event.target.value })} /></Field>}
      <Field label={t("Unit")}><select aria-label={label(t("Unit"))} value={line.unitId} disabled={!units.length} onChange={(event) => change(line.key, { unitId: event.target.value })}>{units.length ? units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>) : <option value="">—</option>}</select></Field>
      {seesCost && <Field label={t("Cost each ({0})", currency)}><input aria-label={label(t("Cost each"))} inputMode="decimal" value={line.cost} placeholder={delivery ? t("Optional") : ""} onChange={(event) => change(line.key, { cost: event.target.value })} /></Field>}
      {delivery && <Field label={t("Note")}><input aria-label={label(t("Note"))} value={line.note} maxLength={240} placeholder={line.damaged.trim() ? t("What is damaged?") : t("Optional")} onChange={(event) => change(line.key, { note: event.target.value })} /></Field>}
      <button type="button" className="icon-button" aria-label={t("Remove line {0}", index + 1)} disabled={lines.length === 1} onClick={() => onChange(lines.filter((row) => row.key !== line.key))}>×</button>
      {line.product && !units.length && <small className="field-error">{t("Mark a unit as “bought in” for this product first.")}</small>}
    </fieldset>;
  })}<button type="button" className="text-button" onClick={() => onChange([...lines, blankLine(Math.max(-1, ...lines.map((line) => line.key)) + 1)])}>{t("＋ Add another product")}</button></div>;
}

/** Method, reference and the account the money leaves or enters. */
export function usePaying(branchId: string) {
  const [draft, setDraft] = useState<TenderDraft>(cashTender);
  const [accountId, setAccountId] = useState("");
  const accounts = useLoad(listAccounts, []);
  const fitting = (accounts.data ?? []).filter((row) => row.isActive && row.branchId === branchId && row.kind === draft.method);
  const chosen = fitting.find((row) => row.id === accountId) ?? fitting.find((row) => row.isDefault) ?? null;
  return { draft, setDraft: (next: TenderDraft) => { if (next.method !== draft.method) setAccountId(""); setDraft(next); }, fitting, chosen, setAccountId, tender: { ...tenderOf(draft), accountId: chosen?.id ?? null } satisfies Tender };
}
export function PayingFields({ paying, askRepeated, errorFor }: { paying: ReturnType<typeof usePaying>; askRepeated: boolean; errorFor: (field: string) => string | undefined }) {
  return <>
    <TenderFields value={paying.draft} onChange={paying.setDraft} askRepeated={askRepeated} error={errorFor("reference")} />
    {paying.fitting.length > 1 && <Field label={t("Account")} error={errorFor("accountId")}><AccountSelect accounts={paying.fitting} value={paying.chosen?.id ?? ""} onChange={paying.setAccountId} /></Field>}
  </>;
}
export function AccountSelect({ accounts, value, onChange }: { accounts: Account[]; value: string; onChange: (id: string) => void }) {
  const branches = new Set(accounts.map((row) => row.branchId)).size > 1;
  return <select value={value} onChange={(event) => onChange(event.target.value)}>{!value && <option value="">{t("Choose account")}</option>}{accounts.map((row) => <option key={row.id} value={row.id}>{word(row.name)}{branches ? ` · ${row.branchName}` : ""}{row.balance !== null ? ` (${row.balance})` : ""}</option>)}</select>;
}
