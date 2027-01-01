import { useState } from "react";
import { Field, FormError, FormPanel, Loaded, Pill, useLoad, useSubmit, type Tone } from "../ui";
import { newRequestId } from "../operations/api";
import { AccountSelect } from "../purchasing/shared";
import { listExpenseCategories, openShift, recordMoney, saveExpenseCategory, submitCount, type Account, type MoneyRecord, type RecordType } from "./api";
import { t, word } from "../i18n";

export const recordNames: Record<RecordType, string> = { opening: t("Opening balance"), expense: t("Expense"), transfer: t("Move between accounts"), contribution: t("Owner put money in"), drawing: t("Owner took money out") };
export const entryNames: Record<string, string> = {
  opening: t("Opening balance"), customer_payment: t("Customer payment"), customer_refund: t("Customer refund"), supplier_payment: t("Supplier payment"), supplier_refund: t("Money back from supplier"),
  expense: t("Expense"), transfer_in: t("Moved in"), transfer_out: t("Moved out"), contribution: t("Owner put money in"), drawing: t("Owner took money out"), adjustment: t("Count difference"), reversal: t("Reversal"),
};
export const entryName = (type: string) => entryNames[type] ?? type.replaceAll("_", " ");
const states: Record<MoneyRecord["status"], [Tone, string]> = { pending: ["wait", t("Awaiting approval")], posted: ["good", t("Paid")], rejected: ["bad", t("Rejected")], reversed: ["plain", t("Reversed")] };
export function RecordState({ record }: { record: MoneyRecord }) {
  const [tone, label] = states[record.status];
  return <Pill tone={tone}>{record.status === "posted" && record.docType !== "expense" ? t("Recorded") : label}</Pill>;
}

const texts: Record<RecordType, string> = {
  expense: t("Rent, transport, wages and other costs that are not goods for sale."), transfer: t("For example banking the day's cash. It creates no income."), contribution: t("The owner's own money added to the business. It is not a sale."),
  drawing: t("Money the owner takes for personal use. It is not an expense."), opening: t("What an account really held when you started using this program. Recorded once for each account."),
};
/** The choice to write a kind of expense that is not in the list yet. */
const ANOTHER = "another";
/** Records one movement of money. `addsKinds`: may also add a kind of expense. */
export function RecordForm({ type, accounts, currency, inCharge, addsKinds = false, startAccount = "", onClose, onDone }: { type: RecordType; accounts: Account[]; currency: string; inCharge: boolean; addsKinds?: boolean; startAccount?: string; onClose: () => void; onDone: (record: MoneyRecord) => void }) {
  const [requestId] = useState(newRequestId);
  const usable = accounts.filter((row) => row.isActive && (type !== "opening" || !row.hasOpening));
  const [form, setForm] = useState({ accountId: startAccount || (usable.find((row) => row.isDefault) ?? usable[0])?.id || "", toAccountId: "", categoryId: "", newKind: "", amount: "", payee: "", reference: "", note: "" });
  const categories = useLoad(async () => (type === "expense" ? (await listExpenseCategories()).filter((row) => row.isActive) : []), [type]);
  const { busy, failure, submit, errorFor } = useSubmit();
  const set = (patch: Partial<typeof form>) => setForm((old) => ({ ...old, ...patch }));
  const from = accounts.find((row) => row.id === form.accountId);
  const targets = accounts.filter((row) => row.isActive && row.branchId === from?.branchId && row.id !== from?.id);
  const kind = async () => {
    if (type !== "expense" || form.categoryId !== ANOTHER) return form.categoryId || null;
    const name = form.newKind.trim().replace(/\s+/g, " ");
    const id = (await saveExpenseCategory(null, name, true)).find((row) => row.name === name)?.id ?? null;
    // Chosen from now on, so that a mistake elsewhere in the form does not add it twice.
    await categories.reload();
    set({ categoryId: id ?? "", newKind: "" });
    return id;
  };
  const save = () => submit(async () => onDone(await recordMoney(requestId, {
    docType: type, accountId: form.accountId, toAccountId: type === "transfer" ? form.toAccountId || null : null, categoryId: type === "expense" ? await kind() : null, amount: form.amount.trim(),
    payee: type === "expense" ? form.payee.trim() || null : null, reference: form.reference.trim() || null, note: form.note.trim() || null, postNow: type !== "expense" || inCharge,
  })));
  return <FormPanel title={recordNames[type]} text={texts[type]} onClose={onClose}><Loaded from={categories}>{(kinds) => <form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    {type === "expense" && <Field label={t("What was it for?")} error={errorFor("categoryId")} hint={kinds.length || addsKinds ? undefined : t("The owner has to add kinds of expense first.")}><select required value={form.categoryId} onChange={(event) => set({ categoryId: event.target.value })}><option value="">{t("Choose")}</option>{kinds.map((row) => <option key={row.id} value={row.id}>{word(row.name)}</option>)}{addsKinds && <option value={ANOTHER}>{t("Something else…")}</option>}</select></Field>}
    {type === "expense" && form.categoryId === ANOTHER && <Field label={t("Name of the new kind")} error={errorFor("name")} hint={t("It stays in the list for the next time.")}><input required autoFocus maxLength={80} placeholder={t("e.g. Fuel")} value={form.newKind} onChange={(event) => set({ newKind: event.target.value })} /></Field>}
    <Field label={type === "transfer" || type === "expense" || type === "drawing" ? t("From account") : t("Account")} error={errorFor("accountId")}><AccountSelect accounts={usable} value={form.accountId} onChange={(accountId) => set({ accountId, toAccountId: "" })} /></Field>
    {type === "transfer" && <Field label={t("To account")} error={errorFor("toAccountId")}><AccountSelect accounts={targets} value={form.toAccountId} onChange={(toAccountId) => set({ toAccountId })} /></Field>}
    <Field label={t("Amount ({0})", currency)} error={errorFor("amount")}><input inputMode="decimal" required value={form.amount} onChange={(event) => set({ amount: event.target.value })} /></Field>
    {type === "expense" && <Field label={t("Paid to (optional)")} error={errorFor("payee")}><input value={form.payee} maxLength={160} onChange={(event) => set({ payee: event.target.value })} /></Field>}
    {type !== "opening" && <Field label={t("Receipt or reference number (optional)")} error={errorFor("reference")}><input value={form.reference} maxLength={80} onChange={(event) => set({ reference: event.target.value })} /></Field>}
    <Field label={t("Note (optional)")} error={errorFor("note")}><input value={form.note} maxLength={500} onChange={(event) => set({ note: event.target.value })} /></Field>
    {type === "expense" && !inCharge && <p className="inline-note">{t("Someone else approves this before the money leaves the account.")}</p>}
    <FormError failure={failure} shown={["categoryId", "name", "accountId", "toAccountId", "amount", "payee", "reference", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !form.accountId}>{busy ? t("Recording…") : type === "expense" && !inCharge ? t("Ask for approval") : t("Record")}</button></div>
  </form>}</Loaded></FormPanel>;
}

/** Counting: open a shift, close it, or compare an account with its cash or statement. */
export function CountForm({ mode, account, currency, inCharge, onClose, onDone }: { mode: "open" | "close" | "check"; account: Account; currency: string; inCharge: boolean; onClose: () => void; onDone: (text: string) => void }) {
  const [requestId, setRequestId] = useState(newRequestId);
  const [counted, setCounted] = useState("");
  const [reason, setReason] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  // The expected amount appears only after counting, so nobody counts towards it.
  const differs = failure?.field === "reason" || reason !== "";
  const save = (event: React.FormEvent) => {
    event.preventDefault();
    void submit(async () => {
      if (mode === "open") { await openShift(requestId, account.id, counted.trim()); onDone(t("Shift opened on {0}.", word(account.name))); return; }
      const count = await submitCount(requestId, { accountId: account.id, counted: counted.trim(), reason: reason.trim() || null, closeShift: mode === "close", acceptNow: inCharge });
      const same = count.difference === "0";
      onDone(`${mode === "close" ? t("Shift closed") : t("Account checked")}. ${same ? t("It matches the records.") : (count.status === "pending" ? t("Difference {0} {1}, waiting for a decision.", currency, count.difference) : t("Difference {0} {1}, accepted.", currency, count.difference))}`);
    });
  };
  const cash = account.kind === "cash";
  const title = mode === "open" ? t("Open a shift on {0}", word(account.name)) : mode === "close" ? t("Close the shift on {0}", word(account.name)) : t("Check {0}", word(account.name));
  return <FormPanel title={title} text={mode === "open" ? t("Count the cash in the drawer before anyone sells.") : cash ? t("Count the cash, then enter what you found.") : t("Enter the balance on the bank or mobile money statement.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={cash ? t("Cash counted ({0})", currency) : t("Balance on the statement ({0})", currency)} error={errorFor("counted")}><input inputMode="decimal" required autoFocus value={counted} onChange={(event) => { setCounted(event.target.value); setRequestId(newRequestId()); }} /></Field>
    {mode !== "open" && differs && <Field label={t("Why is it different?")} error={errorFor("reason")}><input required maxLength={240} value={reason} onChange={(event) => { setReason(event.target.value); setRequestId(newRequestId()); }} /></Field>}
    <FormError failure={failure} shown={["counted", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Working…") : mode === "open" ? t("Open shift") : mode === "close" ? t("Close shift") : t("Compare")}</button></div>
  </form></FormPanel>;
}
