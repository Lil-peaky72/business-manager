import { useState } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Pager, Pill, Segmented, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, newRequestId, type Branch } from "../operations/api";
import { isRepeated, methodName } from "../sales/shared";
import { getInvoice, getSupplier, listSupplierCredits, listSupplierPayments, paySupplier, receiveSupplierRefund, recordSupplierCredit, reverseSupplierPayment, type Invoice, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { PayingFields, SupplierPicker, usePaying } from "./shared";
import { t } from "../i18n";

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
    <PageIntro title={t("Payments & credits")} subtitle={t("Money paid to suppliers, and credit they gave you for returned or overcharged goods.")} action={can && <div className="toolbar-actions"><button className="button secondary" onClick={() => setDoing("refund")}>{t("Money back")}</button><button className="button secondary" onClick={() => setDoing("credit")}>{t("Record credit")}</button><button className="button primary" onClick={() => setDoing("pay")}>{t("Pay supplier")}</button></div>} />
    {doing && <Loaded from={start}>{(data) => <MoneyForm key={doing} doing={doing} {...data} currency={access.me.currency} onClose={() => setDoing(null)} onDone={done} />}</Loaded>}
    <div className="panel"><div className="filter-row"><Segmented label={t("Show")} options={[["payments", t("Payments")], ["credits", t("Credits")]]} value={view} onChange={(next) => { setView(next); setFilter({ ...filter, offset: 0 }); }} /><input className="search-input" type="search" aria-label={t("Search")} placeholder={t("Number, supplier or reference…")} value={filter.search} onChange={(event) => setFilter({ search: event.target.value, offset: 0 })} /></div>
      {view === "payments" ? <Loaded from={payments}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Payment")}</th><th>{t("Supplier")}</th><th>{t("Method")}</th><th>{t("For")}</th><th className="number">{t("Amount")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)} · {row.createdByName}</small></td><td>{row.supplierName}<small>{row.branchName}</small></td><td>{methodName(row.method)}{row.reference && <small>{row.reference}</small>}</td><td>{row.direction === "in" ? t("Money back") : row.allocations.map((share) => share.invoiceNumber).join(", ") || row.note || "—"}</td><td className={row.direction === "in" ? "number change-in" : "number"}><strong>{row.direction === "in" ? "+" : ""}{row.amount}</strong>{row.isReversed && <Pill tone="plain">{t("Reversed")}</Pill>}</td>
        <td className="row-actions">{row.canReverse && <button className="table-action" onClick={() => setAsk({ title: t("Reverse {0}?", row.number), text: t("Only for a payment recorded by mistake. The money returns to the account, and the invoices are owed again."), confirm: t("Reverse payment"), reason: "required", run: async (reason) => { await reverseSupplierPayment(row.id, reason); setRevision((old) => old + 1); notify(t("{0} reversed.", row.number)); } })}>{t("Reverse")}</button>}</td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filter.search ? t("No matching payments") : t("No supplier payments yet")} text={filter.search ? t("Try another search.") : t("Payments appear here with the invoices they settled.")} />}</Loaded>
      : <Loaded from={credits}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Credit")}</th><th>{t("Supplier")}</th><th>{t("Reason")}</th><th className="number">{t("Amount")}</th><th className="number">{t("Not used yet")}</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}><td><strong>{row.number}</strong><small>{longDate(row.businessDate)}</small></td><td><button className="table-action" onClick={() => open("suppliers", row.supplierId)}>{row.supplierName}</button></td><td className="wrap">{row.returnNumber ? t("Goods returned, {0}", row.returnNumber) : row.reason}{row.supplierReference && <small>{row.supplierReference}</small>}</td><td className="number">{row.amount}</td><td className="number"><strong>{row.available}</strong></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filter.search ? t("No matching credits") : t("No supplier credits")} text={filter.search ? t("Try another search.") : t("A credit is made when invoiced goods go back, or when you record one.")} />}</Loaded>}</div>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

const words: Record<Doing, [string, string, string]> = {
  pay: [t("Pay a supplier"), t("The oldest unpaid invoices are settled first."), t("Record payment")],
  credit: [t("Record a supplier credit"), t("For a price correction the supplier agreed to. It lowers what you owe when you use it on an invoice."), t("Record credit")],
  refund: [t("Money back from a supplier"), t("The supplier pays out credit that you have not used."), t("Record money in")],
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
      onDone(t("{0}: {1} {2} paid to {3}.", payment.number, payment.currency, payment.amount, payment.supplierName), "payments");
    } else if (doing === "refund") {
      const payment = await receiveSupplierRefund(requestId, { ...base, tender: paying.tender, reason: form.text.trim() });
      onDone(t("{0}: {1} {2} received from {3}.", payment.number, payment.currency, payment.amount, payment.supplierName), "payments");
    } else {
      const credit = await recordSupplierCredit(requestId, { ...base, supplierReference: form.reference.trim() || null, reason: form.text.trim() });
      onDone(t("{0} recorded.", credit.number), "credits");
    }
  });
  return <FormPanel title={paid ? t("Pay {0}", invoice.number) : title} text={paid ? t("{0} is still owed {1} {2} on this invoice.", invoice.supplierName, invoice.currency, invoice.outstanding) : text} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    {!paid && <Field label={t("Supplier")} error={errorFor("supplierId")} hint={supplier ? t("Owed {0} {1}. Unused credit {0} {2}.", currency, supplier.owed, supplier.credit) : undefined}><SupplierPicker value={supplier} onChange={setSupplier} /></Field>}
    {!paid && branches.length > 1 && <Field label={t("Branch")} error={errorFor("branchId")}><select value={branchId} onChange={(event) => setBranchId(event.target.value)}>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={t("Amount ({0})", currency)} error={errorFor("amount")}><input inputMode="decimal" required value={form.amount} onChange={(event) => setForm({ ...form, amount: event.target.value })} /></Field>
    {doing !== "credit" && <PayingFields paying={paying} askRepeated={isRepeated(failure)} errorFor={errorFor} />}
    {doing === "credit" && <Field label={t("Their credit note number (optional)")} error={errorFor("supplierReference")}><input value={form.reference} maxLength={80} onChange={(event) => setForm({ ...form, reference: event.target.value })} /></Field>}
    <Field label={doing === "pay" ? t("Note (optional)") : t("Reason")} error={errorFor(doing === "pay" ? "note" : "reason")}><input value={form.text} maxLength={240} required={doing !== "pay"} onChange={(event) => setForm({ ...form, text: event.target.value })} /></Field>
    <FormError failure={failure} shown={["supplierId", "branchId", "amount", "reference", "accountId", "supplierReference", "note", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !supplier || !branchId}>{busy ? t("Recording…") : button}</button></div>
  </form></FormPanel>;
}
