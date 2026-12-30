import { useState, type FormEvent } from "react";
import type { ScreenProps } from "../access";
import { ConfirmDialog, Field, FormError, FormPanel, Loaded, PageIntro, longDate, Pill, useLoad, useSubmit, type Ask } from "../ui";
import { PrintButton } from "../print";
import { newRequestId } from "../operations/api";
import { applyCustomerCredit, discardSaleDraft, getCustomer, getSale, postReturn, postSale, previewReturn, recordPayment, reversePayment, type Customer, type ReturnInput, type Sale } from "./api";
import { ReceiptButton } from "./Receipt";
import { PaymentChoice, fullCash, paymentOf } from "./PaymentChoice";
import { SaleState, TenderFields, cashTender, isRepeated, methodName, tenderOf } from "./shared";
import { t } from "../i18n";

export function SaleDetails({ id, access, notify, go, onBack, onEdit }: ScreenProps & { id: string; onBack: () => void; onEdit: (sale: Sale) => void }) {
  const loaded = useLoad(async () => {
    const sale = await getSale(id);
    const customer = sale.customerId && access.can("customer.view") ? await getCustomer(sale.customerId) : null;
    return { sale, customer };
  }, [id]);
  const [form, setForm] = useState<"pay" | "return" | "credit" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const done = async (text: string) => { setForm(null); await loaded.reload(); notify(text); };

  return <section className="page-stack">
    <button className="text-button back-link" onClick={onBack}>{t("← All sales")}</button>
    <Loaded from={loaded}>{({ sale, customer }) => {
      const hasCredit = customer !== null && customer.credit !== "0" && sale.outstanding !== "0" && access.can("payment.allocate");
      return <>
        <PageIntro title={sale.number ?? t("Draft sale")} subtitle={`${sale.customerName ?? t("Walk-in customer")} · ${longDate(sale.businessDate)} · ${sale.locationName}, ${sale.branchName}`} action={<div className="toolbar-actions">
          {sale.status === "posted" && <ReceiptButton sale={sale} />}
          {sale.status === "posted" && <PrintButton title={sale.number ?? t("Sale")} />}
          {sale.canEdit && <button className="button secondary" onClick={() => onEdit(sale)}>{t("Edit draft")}</button>}
          {sale.canEdit && <button className="button secondary" onClick={() => setAsk({ title: t("Discard this draft?"), text: t("It stays in history but can no longer be completed."), confirm: t("Discard draft"), reason: "none", run: async () => { await discardSaleDraft({ id: sale.id, version: sale.version }); await done(t("Draft discarded.")); } })}>{t("Discard")}</button>}
          {sale.canReceivePayment && sale.customerId && <button className="button primary" onClick={() => setForm("pay")}>{t("Receive payment")}</button>}
          {hasCredit && <button className="button secondary" onClick={() => setForm("credit")}>{t("Use credit")}</button>}
          {sale.canReturn && <button className="button secondary" onClick={() => setForm("return")}>{t("Record return")}</button>}
        </div>} />
        {sale.canPost && <CompleteDraft key={sale.version} sale={sale} customer={customer} canReceive={access.can("payment.receive")} canUseCredit={access.can("payment.allocate")} onDone={done} />}
        {form === "pay" && sale.customerId && <PaySale sale={sale} customerId={sale.customerId} onClose={() => setForm(null)} onDone={done} />}
        {form === "credit" && customer && <UseCredit sale={sale} customer={customer} onClose={() => setForm(null)} onDone={done} />}
        {form === "return" && <ReturnForm sale={sale} canRefund={access.can("refund.issue")} onClose={() => setForm(null)} onDone={done} />}
        <div className="panel"><dl className="detail-list">
          <div><dt>{t("Status")}</dt><dd><SaleState sale={sale} /></dd></div><div><dt>{t("Total")}</dt><dd>{sale.currency} {sale.total}</dd></div>
          {sale.discount !== "0" && <div><dt>{t("Discount given")}</dt><dd>{sale.currency} {sale.discount}</dd></div>}{sale.returned !== "0" && <div><dt>{t("Returned")}</dt><dd>{sale.currency} {sale.returned}</dd></div>}
          {sale.status === "posted" && <div><dt>{t("Still owed")}</dt><dd>{sale.currency} {sale.outstanding}</dd></div>}<div><dt>{sale.postedByName ? t("Completed by") : t("Prepared by")}</dt><dd>{sale.postedByName ?? sale.createdByName}</dd></div>
          {sale.customerId && access.can("customer.view") && <div><dt>{t("Customer")}</dt><dd><button className="table-action" onClick={() => go({ page: "customers", id: sale.customerId ?? "" })}>{sale.customerName ?? customer?.name}</button></dd></div>}
          {sale.note && <div className="detail-wide"><dt>{t("Note")}</dt><dd>{sale.note}</dd></div>}
        </dl></div>
        <div className="panel"><div className="panel-heading"><div><h3>{t("Products")}</h3><p>{t("Prices as they were when sold")}</p></div></div><div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Quantity")}</th><th className="number">{t("Price each")}</th><th className="number">{t("Discount")}</th><th className="number">{t("Total")}</th><th className="number">{t("Returned")}</th></tr></thead><tbody>{sale.lines.map((line) => <tr key={line.id}>
          <td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.quantity} {line.unitName}</td><td className="number">{line.unitPrice}{line.isOverride && <small>{line.unitPrice === line.listPrice ? t("Discount by {0}", line.overrideByName ?? t("unknown")) : t("Set price {0} · changed by {1}", line.listPrice ?? t("none"), line.overrideByName ?? t("unknown"))}</small>}</td><td className="number">{line.discount}</td><td className="number"><strong>{line.total}</strong></td><td className="number">{line.returned === "0" ? "—" : `${line.returned} ${line.baseUnit}`}</td>
        </tr>)}</tbody></table></div></div>
        {sale.payments.length > 0 && <div className="panel"><div className="panel-heading"><div><h3>{t("Payments & refunds")}</h3></div></div><div className="table-wrap"><table><thead><tr><th>{t("Number")}</th><th>{t("Date")}</th><th>{t("Method")}</th><th className="number">{t("Amount")}</th><th>{t("By")}</th><th /></tr></thead><tbody>{sale.payments.map((payment) => {
          const here = payment.allocations.find((part) => part.saleId === sale.id)?.amount;
          return <tr key={payment.id}><td><strong>{payment.number}</strong>{payment.isReversed ? <small>{t("Reversed: {0}", payment.reversalReason)}</small> : payment.direction === "out" && <small>{t("Refund")}</small>}</td><td>{longDate(payment.businessDate)}</td><td>{methodName(payment.method)}{payment.reference && <small>{payment.reference}</small>}</td>
            <td className="number"><strong>{payment.direction === "out" ? "−" : ""}{here ?? payment.amount}</strong>{here && here !== payment.amount && <small>{t("of {0}", payment.amount)}</small>}</td><td>{payment.createdByName}</td>
            <td className="row-actions">{payment.isReversed ? <Pill tone="plain">{t("Reversed")}</Pill> : payment.canReverse && <button className="table-action" onClick={() => setAsk({ title: t("Reverse {0}?", payment.number), text: t("For a payment recorded by mistake. The customer owes the amount again."), confirm: t("Reverse payment"), reason: "required", run: async (reason) => { await reversePayment(payment.id, reason); await done(t("{0} reversed.", payment.number)); } })}>{t("Reverse")}</button>}</td></tr>;
        })}</tbody></table></div></div>}
        {sale.returns.length > 0 && <div className="panel"><div className="panel-heading"><div><h3>{t("Returns")}</h3></div></div><div className="table-wrap"><table><thead><tr><th>{t("Number")}</th><th>{t("Date")}</th><th>{t("Reason")}</th><th className="number">{t("Value")}</th></tr></thead><tbody>{sale.returns.map((row) => <tr key={row.id}><td><strong>{row.number}</strong></td><td>{longDate(row.businessDate)}</td><td className="wrap">{row.reason}</td><td className="number">{row.total}</td></tr>)}</tbody></table></div></div>}
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

type Done = (text: string) => Promise<void>;

function CompleteDraft({ sale, customer, canReceive, canUseCredit, onDone }: { sale: Sale; customer: Customer | null; canReceive: boolean; canUseCredit: boolean; onDone: Done }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const [choice, setChoice] = useState(fullCash);
  const complete = () => submit(async () => {
    const posted = await postSale(requestId, { draft: { id: sale.id, version: sale.version }, sale: null, expectedTotal: sale.total, ...paymentOf(choice, sale.total) });
    await onDone(t("{0} completed.", posted.number ?? t("Sale")));
  });
  return <section className="panel" aria-label={t("Complete sale")}><div className="panel-heading"><div><h3>{t("Complete this sale")}</h3><p>{t("Stock leaves {0} now", sale.locationName)}</p></div></div>
    <PaymentChoice value={choice} onChange={setChoice} total={sale.total} currency={sale.currency} customer={customer} canReceive={canReceive} canUseCredit={canUseCredit} errorFor={errorFor} askRepeated={isRepeated(failure)} />
    <FormError failure={failure} shown={["amount", "useCredit", "reference"]} />
    <div className="form-actions"><button className="button primary" disabled={busy || (!canReceive && choice.mode !== "credit")} onClick={() => void complete()}>{busy ? t("Working…") : t("Complete sale")}</button></div>
  </section>;
}

function PaySale({ sale, customerId, onClose, onDone }: { sale: Sale; customerId: string; onClose: () => void; onDone: Done }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const [amount, setAmount] = useState(sale.outstanding);
  const [tender, setTender] = useState(cashTender);
  function pay(event: FormEvent) {
    event.preventDefault();
    void submit(async () => {
      const payment = await recordPayment(requestId, { customerId, branchId: sale.branchId, amount, tender: tenderOf(tender), note: null, allocations: [{ saleId: sale.id, amount }] });
      await onDone(t("{0} recorded.", payment.number));
    });
  }
  return <FormPanel title={t("Receive payment")} text={t("{0} {1} is still owed on this sale.", sale.currency, sale.outstanding)} onClose={onClose}><form className="employee-form" onSubmit={pay}>
    <Field label={t("Amount received ({0})", sale.currency)} error={errorFor("amount") ?? errorFor("allocations")}><input inputMode="decimal" required value={amount} onChange={(event) => setAmount(event.target.value)} /></Field>
    <TenderFields value={tender} onChange={setTender} askRepeated={isRepeated(failure)} error={errorFor("reference")} />
    <FormError failure={failure} shown={["amount", "allocations", "reference"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Record payment")}</button></div>
  </form></FormPanel>;
}

function UseCredit({ sale, customer, onClose, onDone }: { sale: Sale; customer: Customer; onClose: () => void; onDone: Done }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const [amount, setAmount] = useState("");
  function use(event: FormEvent) {
    event.preventDefault();
    void submit(async () => { const left = await applyCustomerCredit(requestId, sale.id, amount); await onDone(t("Credit used. {0} {1} is still owed.", sale.currency, left)); });
  }
  return <FormPanel title={t("Use customer credit")} text={t("{0} has {1} {2} of credit. This sale owes {3}.", customer.name, sale.currency, customer.credit, sale.outstanding)} onClose={onClose}><form className="employee-form" onSubmit={use}>
    <Field label={t("Amount ({0})", sale.currency)} error={errorFor("amount")}><input inputMode="decimal" required value={amount} onChange={(event) => setAmount(event.target.value)} /></Field>
    <FormError failure={failure} shown={["amount"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Use credit")}</button></div>
  </form></FormPanel>;
}

function ReturnForm({ sale, canRefund, onClose, onDone }: { sale: Sale; canRefund: boolean; onClose: () => void; onDone: Done }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const open = sale.lines.filter((line) => line.returnable !== "0");
  const [rows, setRows] = useState<Record<string, { good: string; damaged: string; note: string }>>({});
  const [reason, setReason] = useState("");
  const [refund, setRefund] = useState(true);
  const [tender, setTender] = useState(cashTender);
  const row = (id: string) => rows[id] ?? { good: "", damaged: "", note: "" };
  const change = (id: string, patch: Partial<{ good: string; damaged: string; note: string }>) => setRows({ ...rows, [id]: { ...row(id), ...patch } });
  const lines: ReturnInput["lines"] = open.flatMap((line) => {
    const { good, damaged, note } = row(line.id);
    const base = { saleLineId: line.id, inBaseUnits: true, note: note.trim() || null };
    return [...(good.trim() ? [{ ...base, quantity: good.trim(), disposition: "restock" as const }] : []), ...(damaged.trim() ? [{ ...base, quantity: damaged.trim(), disposition: "damaged" as const }] : [])];
  });
  const key = JSON.stringify(lines);
  const preview = useLoad(async () => (lines.length ? previewReturn({ saleId: sale.id, reason: t("Preview"), refund: null, lines }) : null), [key]);
  const refundable = preview.data !== null && preview.data.refundable !== "0";
  const refunding = refundable && (preview.data?.mustRefund || (refund && canRefund));

  function save(event: FormEvent) {
    event.preventDefault();
    void submit(async () => {
      const done = await postReturn(requestId, { saleId: sale.id, reason, lines, refund: refunding ? tenderOf(tender) : null });
      await onDone(done.refund ? t("{0} recorded. {1} {2} refunded.", done.number, sale.currency, done.refund.amount) : t("{0} recorded.", done.number));
    });
  }
  return <FormPanel title={t("Record return")} text={t("Good items go back into stock. Damaged items are credited but not restocked.")} onClose={onClose}><form className="form-stack" onSubmit={save}>
    <div className="table-wrap inset"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Can be returned")}</th><th>{t("Good")}</th><th>{t("Damaged")}</th><th>{t("Condition (optional)")}</th></tr></thead><tbody>{open.map((line) => <tr key={line.id}>
      <td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.returnable} {line.baseUnit}{line.returnableInUnit && line.returnableInUnit !== line.returnable && <small>{line.returnableInUnit} {line.unitName}</small>}</td>
      <td><span className="with-unit"><input aria-label={t("Good {0}", line.productName)} inputMode="decimal" value={row(line.id).good} onChange={(event) => change(line.id, { good: event.target.value })} /> {line.baseUnit}</span></td><td><span className="with-unit"><input aria-label={t("Damaged {0}", line.productName)} inputMode="decimal" value={row(line.id).damaged} onChange={(event) => change(line.id, { damaged: event.target.value })} /> {line.baseUnit}</span></td>
      <td><input className="cell-input" aria-label={t("Condition {0}", line.productName)} maxLength={240} value={row(line.id).note} onChange={(event) => change(line.id, { note: event.target.value })} /></td>
    </tr>)}</tbody></table></div>
    <Field label={t("Reason")} error={errorFor("reason")}><input required maxLength={240} value={reason} onChange={(event) => setReason(event.target.value)} /></Field>
    {preview.error && <p className="form-error" role="alert">{preview.error}</p>}
    {preview.data && <div className="check-answer" role="status">{t("Value")}{" "}<strong>{sale.currency} {preview.data.total}</strong>{preview.data.reducesDebt !== "0" && <>{" "}{t("· {0} comes off what is owed", preview.data.reducesDebt)}</>}{refundable && <>{" "}{t("· {0} was already paid", preview.data.refundable)}</>}</div>}
    {refundable && !preview.data?.mustRefund && canRefund && <div className="segmented" role="radiogroup" aria-label={t("Paid amount")}><button type="button" role="radio" aria-checked={refund} className={refund ? "selected" : ""} onClick={() => setRefund(true)}>{t("Refund now")}</button><button type="button" role="radio" aria-checked={!refund} className={refund ? "" : "selected"} onClick={() => setRefund(false)}>{t("Keep as customer credit")}</button></div>}
    {refundable && !preview.data?.mustRefund && !canRefund && <p className="empty-inline">{t("The paid amount is kept as customer credit. Someone with refund permission can pay it out.")}</p>}
    {refunding && <div className="employee-form"><TenderFields value={tender} onChange={setTender} error={errorFor("reference")} /></div>}
    <FormError failure={failure} shown={["reason", "reference"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !preview.data || preview.loading}>{busy ? t("Saving…") : t("Record return")}</button></div>
  </form></FormPanel>;
}
