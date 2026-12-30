import { useState } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Pager, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listBranches, newRequestId, type Branch } from "../operations/api";
import { isRepeated } from "../sales/shared";
import { applySupplierCredit, getInvoice, getReceipt, getSupplier, listInvoices, listReceipts, recordInvoice, reverseInvoice, type Invoice, type Receipt, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { InvoiceState, SupplierPicker } from "./shared";
import { t } from "../i18n";

const SIZE = 50;
type Props = Omit<PurchasingProps, "startId">;

/** `startId` is an invoice, `receipt:<id>` to invoice that delivery, `overdue`, or `new`. */
export function InvoicesScreen({ startId, ...props }: PurchasingProps) {
  const receiptId = startId?.startsWith("receipt:") ? startId.slice(8) : null;
  const special = receiptId !== null || startId === "new" || startId === "overdue";
  const [recording, setRecording] = useState(receiptId !== null || startId === "new");
  const [id, setId] = useState(special ? null : startId);
  if (recording) return <InvoiceEditor {...props} receiptId={receiptId} onClose={() => (receiptId ? props.open("deliveries", receiptId) : setRecording(false))} onSaved={(invoice) => { setRecording(false); setId(invoice.id); props.notify(t("{0} recorded. You owe {1} {2} {3} on it.", invoice.number, invoice.supplierName, invoice.currency, invoice.outstanding)); }} />;
  if (id) return <InvoiceDetails {...props} id={id} onBack={() => setId(null)} />;
  return <InvoiceList {...props} startStatus={startId === "overdue" ? "overdue" : ""} onOpen={setId} onNew={() => setRecording(true)} />;
}

function InvoiceList({ access, startStatus, onOpen, onNew }: Props & { startStatus: string; onOpen: (id: string) => void; onNew: () => void }) {
  const [filter, setFilter] = useState({ search: "", status: startStatus, offset: 0 });
  const invoices = useLoad(() => listInvoices({ ...filter, limit: SIZE }), [filter]);
  const filtered = filter.search !== "" || filter.status !== "";
  return <section className="page-stack">
    <PageIntro title={t("Supplier invoices")} subtitle={t("What suppliers charged you. An invoice raises what you owe; a payment lowers it.")} action={access.can("supplier_invoice.record") && <button className="button primary" onClick={onNew}>{t("＋ Record invoice")}</button>} />
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label={t("Search invoices")} placeholder={t("Number, supplier or reference…")} value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value, offset: 0 })} />
      <select className="search-input" aria-label={t("Invoice status")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value, offset: 0 })}><option value="">{t("All invoices")}</option><option value="open">{t("Not fully paid")}</option><option value="overdue">{t("Overdue")}</option></select></div>
      <Loaded from={invoices}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Invoice")}</th><th>{t("Supplier")}</th><th>{t("Their reference")}</th><th>{t("Due")}</th><th className="number">{t("Total")}</th><th className="number">{t("Still owed")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{row.isOpening ? t("Opening debt since ") : ""}{longDate(row.invoiceDate)}</small></td><td>{row.supplierName}<small>{row.branchName}</small></td><td>{row.supplierReference || "—"}</td><td>{row.dueDate ? longDate(row.dueDate) : "—"}</td><td className="number">{row.total}</td><td className="number"><strong>{row.outstanding}</strong></td><td><InvoiceState invoice={row} /></td>
        <td className="row-actions"><button className="table-action" aria-label={t("Open {0}", row.number)} onClick={() => onOpen(row.id)}>{t("Open")}</button></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filtered ? t("No matching invoices") : t("No supplier invoices yet")} text={filtered ? t("Change the search or the status.") : t("Record an invoice when a supplier charges you for a delivery.")} />}</Loaded></div>
  </section>;
}

function InvoiceEditor({ access, receiptId, onClose, onSaved }: Props & { receiptId: string | null; onClose: () => void; onSaved: (invoice: Invoice) => void }) {
  const start = useLoad(async () => {
    const [branches, receipt] = await Promise.all([listBranches(), receiptId ? getReceipt(receiptId) : null]);
    return { branches: branches.filter((row) => row.isActive), receipt, supplier: receipt ? await getSupplier(receipt.supplierId) : null };
  }, [receiptId]);
  return <section className="page-stack"><BackLink onClick={onClose}>{t("Back")}</BackLink><Loaded from={start}>{(data) => <InvoiceForm {...data} today={access.me.today} currency={access.me.currency} onClose={onClose} onSaved={onSaved} />}</Loaded></section>;
}

type Charge = { key: number; description: string; amount: string };
function InvoiceForm({ branches, receipt, supplier: startSupplier, today, currency, onClose, onSaved }: { branches: Branch[]; receipt: Receipt | null; supplier: Supplier | null; today: string; currency: string; onClose: () => void; onSaved: (invoice: Invoice) => void }) {
  const [requestId] = useState(newRequestId);
  const [supplier, setSupplier] = useState(startSupplier);
  const [head, setHead] = useState({ branchId: receipt?.branchId ?? branches[0]?.id ?? "", reference: "", invoiceDate: today, dueDate: "", note: "", total: "" });
  const [goods, setGoods] = useState<Record<string, { quantity: string; amount: string }>>({});
  const [charges, setCharges] = useState<Charge[]>([]);
  const [repeated, setRepeated] = useState(false);
  const { busy, failure, submit, errorFor } = useSubmit();
  // Everything this supplier delivered to the branch that no invoice covers yet.
  const open = useLoad(async () => {
    if (!supplier || !head.branchId) return [];
    const page = await listReceipts({ supplierId: supplier.id, branchId: head.branchId, limit: 100 });
    const details = await Promise.all(page.items.filter((row) => !row.isReversed).map((row) => getReceipt(row.id)));
    return details.flatMap((row) => row.lines.filter((line) => line.toInvoice !== "0").map((line) => ({ ...line, receiptNumber: row.number, receiptId: row.id })));
  }, [supplier?.id, head.branchId]);
  const available = open.data ?? [];
  const valueOf = (line: (typeof available)[number]) => goods[line.id] ?? { quantity: line.receiptId === receipt?.id ? line.toInvoice : "", amount: "" };
  const change = (line: (typeof available)[number], patch: Partial<{ quantity: string; amount: string }>) => setGoods((old) => ({ ...old, [line.id]: { ...valueOf(line), ...patch } }));
  const chosen = available.filter((line) => valueOf(line).amount.trim());
  const extra = charges.filter((line) => line.description.trim() && line.amount.trim());
  const save = () => submit(async () => onSaved(await recordInvoice(requestId, {
    supplierId: supplier!.id, branchId: head.branchId, supplierReference: head.reference.trim() || null, invoiceDate: head.invoiceDate, dueDate: head.dueDate || null, note: head.note.trim() || null, total: head.total.trim(), allowRepeatedReference: repeated,
    lines: [...chosen.map((line) => ({ receiptLineId: line.id, quantity: valueOf(line).quantity.trim() || line.toInvoice, inBaseUnits: true, description: null, amount: valueOf(line).amount.trim() })), ...extra.map((line) => ({ receiptLineId: null, quantity: null, inBaseUnits: false, description: line.description.trim(), amount: line.amount.trim() }))],
  })));
  return <FormPanel title={t("Record a supplier invoice")} text={t("Copy it from the paper the supplier gave you. The total is checked against the lines.")} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <Field label={t("Supplier")} error={errorFor("supplierId")}>{receipt ? <input value={supplier?.name ?? ""} readOnly /> : <SupplierPicker value={supplier} onChange={setSupplier} />}</Field>
    <Field label={t("Invoice number on the paper (optional)")} error={errorFor("supplierReference")}><input value={head.reference} maxLength={80} onChange={(event) => { setRepeated(false); setHead({ ...head, reference: event.target.value }); }} /></Field>
    <Field label={t("Invoice date")} error={errorFor("invoiceDate")}><input type="date" required value={head.invoiceDate} onChange={(event) => setHead({ ...head, invoiceDate: event.target.value })} /></Field>
    <Field label={t("Due date (optional)")} error={errorFor("dueDate")} hint={supplier?.paymentTermsDays ? t("Left empty: {0} days after the invoice date.", supplier.paymentTermsDays) : undefined}><input type="date" value={head.dueDate} onChange={(event) => setHead({ ...head, dueDate: event.target.value })} /></Field>
    {branches.length > 1 && <Field label={t("Branch")} error={errorFor("branchId")}><select value={head.branchId} disabled={receipt !== null} onChange={(event) => setHead({ ...head, branchId: event.target.value })}>{branches.map((row) => <option key={row.id} value={row.id}>{row.name}</option>)}</select></Field>}
    <Field label={t("Note (optional)")} error={errorFor("note")}><input value={head.note} maxLength={500} onChange={(event) => setHead({ ...head, note: event.target.value })} /></Field>
    <div className="detail-wide"><h4 className="form-title">{t("Goods delivered and not invoiced yet")}</h4>
      <Loaded from={open}>{() => available.length ? <div className="table-wrap inset"><table><thead><tr><th>{t("Product")}</th><th>{t("Delivery")}</th><th>{t("Quantity")}</th><th>{t("Amount ({0})", currency)}</th></tr></thead><tbody>{available.map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.unitCost ? t("Cost {0} per {1}", line.unitCost, line.unitName) : line.sku}</small></td><td>{line.receiptNumber}</td>
        <td><span className="with-unit"><input aria-label={t("Quantity of {0}, {1}", line.productName, line.receiptNumber)} inputMode="decimal" placeholder={line.toInvoice} value={valueOf(line).quantity} onChange={(event) => change(line, { quantity: event.target.value })} />{line.baseUnit}</span></td><td><input className="cell-input" aria-label={t("Amount for {0}, {1}", line.productName, line.receiptNumber)} inputMode="decimal" value={valueOf(line).amount} onChange={(event) => change(line, { amount: event.target.value })} /></td></tr>)}</tbody></table></div>
        : <p className="empty-inline">{supplier ? t("Everything from this supplier is already invoiced. You can still add other charges.") : t("Choose the supplier first.")}</p>}</Loaded></div>
    <div className="line-editor"><h4 className="form-title">{t("Other charges, such as transport")}</h4>{charges.map((line, index) => <fieldset className="line-row" key={line.key}><legend>{t("Charge {0}", index + 1)}</legend><Field label={t("What for")}><input aria-label={t("What for, charge {0}", index + 1)} maxLength={160} value={line.description} onChange={(event) => setCharges(charges.map((row) => (row.key === line.key ? { ...row, description: event.target.value } : row)))} /></Field><Field label={t("Amount ({0})", currency)}><input aria-label={t("Amount, charge {0}", index + 1)} inputMode="decimal" value={line.amount} onChange={(event) => setCharges(charges.map((row) => (row.key === line.key ? { ...row, amount: event.target.value } : row)))} /></Field><button type="button" className="icon-button" aria-label={t("Remove charge {0}", index + 1)} onClick={() => setCharges(charges.filter((row) => row.key !== line.key))}>×</button></fieldset>)}
      <button type="button" className="text-button" onClick={() => setCharges([...charges, { key: Math.max(0, ...charges.map((row) => row.key)) + 1, description: "", amount: "" }])}>{t("＋ Add a charge")}</button></div>
    <Field label={t("Invoice total ({0})", currency)} error={errorFor("total")}><input inputMode="decimal" required value={head.total} onChange={(event) => setHead({ ...head, total: event.target.value })} /></Field>
    {isRepeated(failure) && <label className="check-row"><input type="checkbox" checked={repeated} onChange={(event) => setRepeated(event.target.checked)} />{" "}{t("This is a different invoice with the same number")}</label>}
    <FormError failure={failure} shown={["supplierId", "supplierReference", "invoiceDate", "dueDate", "branchId", "note", "total"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !supplier || !head.branchId || !(chosen.length + extra.length)}>{busy ? t("Recording…") : t("Record invoice")}</button></div>
  </form></FormPanel>;
}

function InvoiceDetails({ access, notify, open, id, onBack }: Props & { id: string; onBack: () => void }) {
  const loaded = useLoad(async () => { const invoice = await getInvoice(id); return { invoice, supplier: await getSupplier(invoice.supplierId) }; }, [id]);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [crediting, setCrediting] = useState(false);
  return <section className="page-stack"><BackLink onClick={onBack}>{t("All invoices")}</BackLink>
    <Loaded from={loaded}>{({ invoice, supplier }) => {
      const reverse = () => setAsk({ title: t("Reverse {0}?", invoice.number), text: t("Only for an invoice recorded by mistake. You no longer owe it, and the delivery can be invoiced again."), confirm: t("Reverse invoice"), reason: "required", run: async (reason) => { await reverseInvoice(invoice.id, reason); await loaded.reload(); notify(t("{0} reversed.", invoice.number)); } });
      return <>
        <PageIntro title={invoice.number} subtitle={`${invoice.supplierName} · ${longDate(invoice.invoiceDate)}`} action={<div className="toolbar-actions no-print">{invoice.canReverse && <button className="button secondary" onClick={reverse}>{t("Reverse")}</button>}{invoice.canPay && supplier.credit !== "0" && <button className="button secondary" onClick={() => setCrediting(true)}>{t("Use credit ({0})", supplier.credit)}</button>}{invoice.canPay && <button className="button primary" onClick={() => open("payments", `invoice:${invoice.id}`)}>{t("Pay")}</button>}</div>} />
        {crediting && <UseCredit invoice={invoice} available={supplier.credit} onClose={() => setCrediting(false)} onDone={async () => { setCrediting(false); await loaded.reload(); notify(t("Credit used on this invoice.")); }} />}
        <div className="panel"><div className="panel-heading"><h3>{t("Invoice")}</h3><InvoiceState invoice={invoice} /></div>
          <Facts items={[[t("Supplier"), <button key="s" className="table-action" onClick={() => open("suppliers", invoice.supplierId)}>{invoice.supplierName}</button>], [t("Their reference"), invoice.supplierReference], [t("Branch"), invoice.branchName], [t("Due"), invoice.dueDate && longDate(invoice.dueDate)], [t("Total"), `${invoice.currency} ${invoice.total}`], [t("Still owed"), `${invoice.currency} ${invoice.outstanding}`], [t("Recorded by"), invoice.createdByName], [t("Reversed by"), invoice.reversedByName], [t("Reason"), invoice.reversalReason], [t("Note"), invoice.note]]} />
          <div className="table-wrap"><table><thead><tr><th>{t("For")}</th><th>{t("Delivery")}</th><th className="number">{t("Quantity")}</th>{access.can("cost.view") && <th className="number">{t("At delivery cost")}</th>}<th className="number">{t("Amount")}</th></tr></thead><tbody>{invoice.lines.map((line, index) => <tr key={index}><td><strong>{line.description}</strong>{line.sku && <small>{line.sku}</small>}</td><td>{line.receiptNumber ?? "—"}</td><td className="number">{line.quantity ? `${line.quantity} ${line.baseUnit ?? ""}` : "—"}</td>{access.can("cost.view") && <td className="number">{line.expectedAmount ?? "—"}</td>}<td className="number"><strong>{line.amount}</strong></td></tr>)}</tbody></table></div></div>
      </>;
    }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}
function UseCredit({ invoice, available, onClose, onDone }: { invoice: Invoice; available: string; onClose: () => void; onDone: () => Promise<void> }) {
  const [requestId] = useState(newRequestId);
  const [amount, setAmount] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  return <FormPanel title={t("Use supplier credit")} text={t("{0} owes you {1} {2} in unused credit.", invoice.supplierName, invoice.currency, available)} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void submit(async () => { await applySupplierCredit(requestId, invoice.id, amount.trim()); await onDone(); }); }}>
    <Field label={t("Amount ({0})", invoice.currency)} error={errorFor("amount")}><input inputMode="decimal" required autoFocus value={amount} onChange={(event) => setAmount(event.target.value)} /></Field><FormError failure={failure} shown={["amount"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Working…") : t("Use credit")}</button></div></form></FormPanel>;
}
