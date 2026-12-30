import { useState } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Pager, Pill, Segmented, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, newRequestId, type Branch } from "../operations/api";
import { isRepeated, methodName } from "../sales/shared";
import { getInvoice, getSupplier, listSupplierCredits, listSupplierPayments, paySupplier, receiveSupplierRefund, recordSupplierCredit, reverseSupplierPayment, type Invoice, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { PayingFields, SupplierPicker, usePaying } from "./shared";

const SIZE = 50;
type Doing = "pay" | "credit" | "refund";

/** `startId` may be `invoice:<id>` or `supplier:<id>` to pay, or `credit:<id>` or `refund:<id>` for a supplier. */
export function PaymentsScreen({ startId, access, notify, open }: PurchasingProps) {
  const [kind, target] = startId?.split(":") ?? [];
  const [doing, setDoing] = useState<Doing | null>(kind === "invoice" || kind === "supplier" ? "pay" : kind === "credit" || kind === "refund" ? kind : null);
  const [view, setView] = useState<"payments" | "credits">(kind === "credit" ? "credits" : "payments");
  const [filter, setFilter] = useState({ search: "", offset: 0 });
  const [revision, setRevision] = useState(0);
  const [ask, setAsk] = useState<Ask | null>(null);
  const payments = useLoad(() => listSupplierPayments({ ...filter, limit: SIZE }), [filter, revision]);
  const credits = useLoad(() => listSupplierCredits({ ...filter, limit: SIZE }), [filter, revision]);
  const start = useLoad(async () => {
    const invoice = kind === "invoice" && target ? await getInvoice(target) : null;
    const supplierId = invoice?.supplierId ?? target;
    const [branches, supplier] = await Promise.all([doing ? listBranches() : [], supplierId ? getSupplier(supplierId) : null]);
    return { branches: branches.filter((row) => row.isActive), invoice, supplier };
  }, [startId, doing !== null]);
  const done = (text: string, next: "payments" | "credits") => { setDoing(null); setView(next); setRevision((old) => old + 1); notify(text); };
  const can = access.can("supplier_payment.record");
  return <section className="page-stack">
    <PageIntro title="Payments & credits" subtitle="Money paid to suppliers, and credit they gave you for returned or overcharged goods." action={can && <div className="toolbar-actions"><button className="button secondary" onClick={() => setDoing("refund")}>Money back</button><button className="button secondary" onClick={() => setDoing("credit")}>Record credit</button><button className="button primary" onClick={() => setDoing("pay")}>Pay supplier</button></div>} />
    {doing && <Loaded from={start}>{(data) => <MoneyForm key={doing} doing={doing} {...data} currency={access.me.currency} onClose={() => setDoing(null)} onDone={done} />}</Loaded>}
    <div className="panel"><div className="filter-row"><Segmented label="Show" options={[["payments", "Payments"], ["credits", "Credits"]]} value={view} onChange={(next) => { setView(next); setFilter({ ...filter, offset: 0 }); }} /><input className="search-input" type="search" aria-label="Search" placeholder="Number, supplier or reference…" value={filter.search} onChange={(event) => setFilter({ search: event.target.value, offset: 0 })} /></div>
      {view === "payments" ? <Loaded from={payments}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Payment</th><th>Supplier</th><th>Method</th><th>For</th><th className="number">Amount</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)} · {row.createdByName}</small></td><td>{row.supplierName}<small>{row.branchName}</small></td><td>{methodName(row.method)}{row.reference && <small>{row.reference}</small>}</td><td>{row.direction === "in" ? "Money back" : row.allocations.map((share) => share.invoiceNumber).join(", ") || row.note || "—"}</td><td className={row.direction === "in" ? "number change-in" : "number"}><strong>{row.direction === "in" ? "+" : ""}{row.amount}</strong>{row.isReversed && <Pill tone="plain">Reversed</Pill>}</td>
        <td className="row-actions">{row.canReverse && <button className="table-action" onClick={() => setAsk({ title: `Reverse ${row.number}?`, text: "Only for a payment recorded by mistake. The money returns to the account, and the invoices are owed again.", confirm: "Reverse payment", reason: "required", run: async (reason) => { await reverseSupplierPayment(row.id, reason); setRevision((old) => old + 1); notify(`${row.number} reversed.`); } })}>Reverse</button>}</td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filter.search ? "No matching payments" : "No supplier payments yet"} text={filter.search ? "Try another search." : "Payments appear here with the invoices they settled."} />}</Loaded>
      : <Loaded from={credits}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Credit</th><th>Supplier</th><th>Reason</th><th className="number">Amount</th><th className="number">Not used yet</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><strong>{row.number}</strong><small>{longDate(row.businessDate)}</small></td><td><button className="table-action" onClick={() => open("suppliers", row.supplierId)}>{row.supplierName}</button></td><td className="wrap">{row.returnNumber ? `Goods returned, ${row.returnNumber}` : row.reason}{row.supplierReference && <small>{row.supplierReference}</small>}</td><td className="number">{row.amount}</td><td className="number"><strong>{row.available}</strong></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filter.search ? "No matching credits" : "No supplier credits"} text={filter.search ? "Try another search." : "A credit is made when invoiced goods go back, or when you record one."} />}</Loaded>}</div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

const words: Record<Doing, [string, string, string]> = {
  pay: ["Pay a supplier", "The oldest unpaid invoices are settled first.", "Record payment"],
  credit: ["Record a supplier credit", "For a price correction the supplier agreed to. It lowers what you owe when you use it on an invoice.", "Record credit"],
  refund: ["Money back from a supplier", "The supplier pays out credit that you have not used.", "Record money in"],
};
function MoneyForm({ doing, branches, invoice, supplier: startSupplier, currency, onClose, onDone }: { doing: Doing; branches: Branch[]; invoice: Invoice | null; supplier: Supplier | null; currency: string; onClose: () => void; onDone: (text: string, view: "payments" | "credits") => void }) {
  const [requestId] = useState(newRequestId);
  const [supplier, setSupplier] = useState(startSupplier);
  const [branchId, setBranchId] = useState(invoice?.branchId ?? branches[0]?.id ?? "");
  const [form, setForm] = useState({ amount: "", text: "", reference: "" });
  const paying = usePaying(branchId);
  const { busy, failure, submit, errorFor } = useSubmit();
  const paid = doing === "pay" && invoice !== null;
  const [title, text, button] = words[doing];
  const save = () => submit(async () => {
    const amount = form.amount.trim();
    const base = { supplierId: supplier!.id, branchId, amount };
    if (doing === "pay") {
      const payment = await paySupplier(requestId, { ...base, tender: paying.tender, note: form.text.trim() || null, allocations: invoice ? [{ invoiceId: invoice.id, amount }] : null });
      onDone(`${payment.number}: ${payment.currency} ${payment.amount} paid to ${payment.supplierName}.`, "payments");
    } else if (doing === "refund") {
      const payment = await receiveSupplierRefund(requestId, { ...base, tender: paying.tender, reason: form.text.trim() });
      onDone(`${payment.number}: ${payment.currency} ${payment.amount} received from ${payment.supplierName}.`, "payments");
    } else {
      const credit = await recordSupplierCredit(requestId, { ...base, supplierReference: form.reference.trim() || null, reason: form.text.trim() });
      onDone(`${credit.number} recorded.`, "credits");
    }
  });
  return <FormPanel title={paid ? `Pay ${invoice.number}` : title} text={paid ? `${invoice.supplierName} is still owed ${invoice.currency} ${invoice.outstanding} on this invoice.` : text} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    {!paid && <Field label="Supplier" error={errorFor("supplierId")} hint={supplier ? `Owed ${currency} ${supplier.owed}. Unused credit ${currency} ${supplier.credit}.` : undefined}><SupplierPicker value={supplier} onChange={setSupplier} /></Field>}
    {!paid && branches.length > 1 && <Field label="Branch" error={errorFor("branchId")}><select value={branchId} onChange={(event) => setBranchId(event.target.value)}>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={`Amount (${currency})`} error={errorFor("amount")}><input inputMode="decimal" required value={form.amount} onChange={(event) => setForm({ ...form, amount: event.target.value })} /></Field>
    {doing !== "credit" && <PayingFields paying={paying} askRepeated={isRepeated(failure)} errorFor={errorFor} />}
    {doing === "credit" && <Field label="Their credit note number (optional)" error={errorFor("supplierReference")}><input value={form.reference} maxLength={80} onChange={(event) => setForm({ ...form, reference: event.target.value })} /></Field>}
    <Field label={doing === "pay" ? "Note (optional)" : "Reason"} error={errorFor(doing === "pay" ? "note" : "reason")}><input value={form.text} maxLength={240} required={doing !== "pay"} onChange={(event) => setForm({ ...form, text: event.target.value })} /></Field>
    <FormError failure={failure} shown={["supplierId", "branchId", "amount", "reference", "accountId", "supplierReference", "note", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy || !supplier || !branchId}>{busy ? "Recording…" : button}</button></div>
  </form></FormPanel>;
}
