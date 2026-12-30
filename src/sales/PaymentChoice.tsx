import { Field } from "../ui";
import type { Customer, PaymentPart } from "./api";
import { TenderFields, cashTender, tenderOf, type TenderDraft } from "./shared";
import { t } from "../i18n";

export type Choice = { mode: "full" | "part" | "credit"; amount: string; tender: TenderDraft; useCredit: string };
export const fullCash: Choice = { mode: "full", amount: "", tender: cashTender, useCredit: "" };

/** Turns the choice into what the backend expects. It checks every amount again. */
export function paymentOf(choice: Choice, total: string): { payment: PaymentPart | null; useCredit: string | null } {
  const useCredit = choice.useCredit.trim() || null;
  if (choice.mode === "credit" || (choice.mode === "full" && total === "0")) return { payment: null, useCredit };
  return { payment: { amount: choice.mode === "full" ? total : choice.amount.trim(), tender: tenderOf(choice.tender) }, useCredit };
}

/** How a sale is paid: in full, in part, or on credit. */
export function PaymentChoice({ value, onChange, total, currency, customer, canReceive, canUseCredit, errorFor, askRepeated }: {
  value: Choice; onChange: (value: Choice) => void; total: string; currency: string; customer: Customer | null; canReceive: boolean; canUseCredit: boolean;
  errorFor: (field: string) => string | undefined; askRepeated: boolean;
}) {
  const hasCredit = canUseCredit && customer !== null && customer.credit !== "0";
  const modes: [Choice["mode"], string, boolean][] = [
    ["full", t("Paid in full"), canReceive && !value.useCredit.trim()],
    ["part", t("Part payment"), canReceive && customer !== null],
    ["credit", t("On credit"), customer !== null],
  ];
  return <div className="pay-choice">
    <div className="segmented" role="radiogroup" aria-label={t("Payment")}>{modes.map(([id, label, allowed]) => <button key={id} type="button" role="radio" aria-checked={value.mode === id} disabled={!allowed} className={value.mode === id ? "selected" : ""} onClick={() => onChange({ ...value, mode: id })}>{label}</button>)}</div>
    {!customer && <p className="empty-inline">{t("A walk-in customer pays in full. Choose a customer to sell on credit.")}</p>}
    {customer && !customer.creditAllowed && value.mode !== "full" && <p className="form-error">{t("{0} is not allowed to buy on credit yet. The owner can allow it under Customers.", customer.name)}</p>}
    {hasCredit && <Field label={t("Use customer credit ({0} {1} available)", currency, customer.credit)} error={errorFor("useCredit")}><input inputMode="decimal" value={value.useCredit} onChange={(event) => onChange({ ...value, useCredit: event.target.value, mode: event.target.value.trim() && value.mode === "full" ? "part" : value.mode })} /></Field>}
    {value.mode === "full" && <p className="pay-total">{t("Receiving")}{" "}<strong>{currency} {total}</strong></p>}
    {value.mode === "part" && <Field label={t("Amount received ({0})", currency)} error={errorFor("amount")}><input inputMode="decimal" value={value.amount} onChange={(event) => onChange({ ...value, amount: event.target.value })} /></Field>}
    {value.mode !== "credit" && <TenderFields value={value.tender} onChange={(tender) => onChange({ ...value, tender })} askRepeated={askRepeated} error={errorFor("reference")} />}
  </div>;
}
