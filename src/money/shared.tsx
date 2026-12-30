import { useState } from "react";
import { Field, FormError, FormPanel, Loaded, Pill, useLoad, useSubmit, type Tone } from "../ui";
import { newRequestId } from "../operations/api";
import { AccountSelect } from "../purchasing/shared";
import { listExpenseCategories, openShift, recordMoney, submitCount, type Account, type MoneyRecord, type RecordType } from "./api";

export const recordNames: Record<RecordType, string> = { opening: "Opening balance", expense: "Expense", transfer: "Move between accounts", contribution: "Owner put money in", drawing: "Owner took money out" };
export const entryNames: Record<string, string> = {
  opening: "Opening balance", customer_payment: "Customer payment", customer_refund: "Customer refund", supplier_payment: "Supplier payment", supplier_refund: "Money back from supplier",
  expense: "Expense", transfer_in: "Moved in", transfer_out: "Moved out", contribution: "Owner put money in", drawing: "Owner took money out", adjustment: "Count difference", reversal: "Reversal",
};
export const entryName = (type: string) => entryNames[type] ?? type.replaceAll("_", " ");
const states: Record<MoneyRecord["status"], [Tone, string]> = { pending: ["wait", "Awaiting approval"], posted: ["good", "Paid"], rejected: ["bad", "Rejected"], reversed: ["plain", "Reversed"] };
export function RecordState({ record }: { record: MoneyRecord }) {
  const [tone, label] = states[record.status];
  return <Pill tone={tone}>{record.status === "posted" && record.docType !== "expense" ? "Recorded" : label}</Pill>;
}

const texts: Record<RecordType, string> = {
  expense: "Rent, transport, wages and other costs that are not goods for sale.", transfer: "For example banking the day's cash. It creates no income.", contribution: "The owner's own money added to the business. It is not a sale.",
  drawing: "Money the owner takes for personal use. It is not an expense.", opening: "What an account really held when you started using this program. Recorded once for each account.",
};
/** Records one movement of money. */
export function RecordForm({ type, accounts, currency, isOwner, startAccount = "", onClose, onDone }: { type: RecordType; accounts: Account[]; currency: string; isOwner: boolean; startAccount?: string; onClose: () => void; onDone: (record: MoneyRecord) => void }) {
  const [requestId] = useState(newRequestId);
  const usable = accounts.filter((row) => row.isActive && (type !== "opening" || !row.hasOpening));
  const [form, setForm] = useState({ accountId: startAccount || (usable.find((row) => row.isDefault) ?? usable[0])?.id || "", toAccountId: "", categoryId: "", amount: "", payee: "", reference: "", note: "" });
  const categories = useLoad(async () => (type === "expense" ? (await listExpenseCategories()).filter((row) => row.isActive) : []), [type]);
  const { busy, failure, submit, errorFor } = useSubmit();
  const set = (patch: Partial<typeof form>) => setForm((old) => ({ ...old, ...patch }));
  const from = accounts.find((row) => row.id === form.accountId);
  const targets = accounts.filter((row) => row.isActive && row.branchId === from?.branchId && row.id !== from?.id);
  const save = () => submit(async () => onDone(await recordMoney(requestId, {
    docType: type, accountId: form.accountId, toAccountId: type === "transfer" ? form.toAccountId || null : null, categoryId: type === "expense" ? form.categoryId || null : null, amount: form.amount.trim(),
    payee: type === "expense" ? form.payee.trim() || null : null, reference: form.reference.trim() || null, note: form.note.trim() || null, postNow: type !== "expense" || isOwner,
  })));
  return <FormPanel title={recordNames[type]} text={texts[type]} onClose={onClose}><Loaded from={categories}>{(kinds) => <form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    {type === "expense" && <Field label="What was it for?" error={errorFor("categoryId")} hint={kinds.length ? undefined : "Add a kind of expense first, with the Kinds of expense button."}><select required value={form.categoryId} onChange={(event) => set({ categoryId: event.target.value })}><option value="">Choose</option>{kinds.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={type === "transfer" || type === "expense" || type === "drawing" ? "From account" : "Account"} error={errorFor("accountId")}><AccountSelect accounts={usable} value={form.accountId} onChange={(accountId) => set({ accountId, toAccountId: "" })} /></Field>
    {type === "transfer" && <Field label="To account" error={errorFor("toAccountId")}><AccountSelect accounts={targets} value={form.toAccountId} onChange={(toAccountId) => set({ toAccountId })} /></Field>}
    <Field label={`Amount (${currency})`} error={errorFor("amount")}><input inputMode="decimal" required value={form.amount} onChange={(event) => set({ amount: event.target.value })} /></Field>
    {type === "expense" && <Field label="Paid to (optional)" error={errorFor("payee")}><input value={form.payee} maxLength={160} onChange={(event) => set({ payee: event.target.value })} /></Field>}
    {type !== "opening" && <Field label="Receipt or reference number (optional)" error={errorFor("reference")}><input value={form.reference} maxLength={80} onChange={(event) => set({ reference: event.target.value })} /></Field>}
    <Field label="Note (optional)" error={errorFor("note")}><input value={form.note} maxLength={500} onChange={(event) => set({ note: event.target.value })} /></Field>
    {type === "expense" && !isOwner && <p className="inline-note">Someone else approves this before the money leaves the account.</p>}
    <FormError failure={failure} shown={["categoryId", "accountId", "toAccountId", "amount", "payee", "reference", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy || !form.accountId}>{busy ? "Recording…" : type === "expense" && !isOwner ? "Ask for approval" : "Record"}</button></div>
  </form>}</Loaded></FormPanel>;
}

/** Counting: open a shift, close it, or compare an account with its cash or statement. */
export function CountForm({ mode, account, currency, isOwner, onClose, onDone }: { mode: "open" | "close" | "check"; account: Account; currency: string; isOwner: boolean; onClose: () => void; onDone: (text: string) => void }) {
  const [requestId, setRequestId] = useState(newRequestId);
  const [counted, setCounted] = useState("");
  const [reason, setReason] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  // The expected amount appears only after counting, so nobody counts towards it.
  const differs = failure?.field === "reason" || reason !== "";
  const save = (event: React.FormEvent) => {
    event.preventDefault();
    void submit(async () => {
      if (mode === "open") { await openShift(requestId, account.id, counted.trim()); onDone(`Shift opened on ${account.name}.`); return; }
      const count = await submitCount(requestId, { accountId: account.id, counted: counted.trim(), reason: reason.trim() || null, closeShift: mode === "close", acceptNow: isOwner });
      const same = count.difference === "0";
      onDone(`${mode === "close" ? "Shift closed" : "Account checked"}. ${same ? "It matches the records." : `Difference ${currency} ${count.difference}${count.status === "pending" ? ", waiting for a decision" : ", accepted"}.`}`);
    });
  };
  const cash = account.kind === "cash";
  const title = mode === "open" ? `Open a shift on ${account.name}` : mode === "close" ? `Close the shift on ${account.name}` : `Check ${account.name}`;
  return <FormPanel title={title} text={mode === "open" ? "Count the cash in the drawer before anyone sells." : cash ? "Count the cash, then enter what you found." : "Enter the balance on the bank or mobile money statement."} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={cash ? `Cash counted (${currency})` : `Balance on the statement (${currency})`} error={errorFor("counted")}><input inputMode="decimal" required autoFocus value={counted} onChange={(event) => { setCounted(event.target.value); setRequestId(newRequestId()); }} /></Field>
    {mode !== "open" && differs && <Field label="Why is it different?" error={errorFor("reason")}><input required maxLength={240} value={reason} onChange={(event) => { setReason(event.target.value); setRequestId(newRequestId()); }} /></Field>}
    <FormError failure={failure} shown={["counted", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Working…" : mode === "open" ? "Open shift" : mode === "close" ? "Close shift" : "Compare"}</button></div>
  </form></FormPanel>;
}
