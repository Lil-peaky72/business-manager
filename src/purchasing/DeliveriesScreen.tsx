import { useState } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Pager, Pill, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listLocations, newRequestId, productOptions, type Location, type ProductOption } from "../operations/api";
import { PrintButton } from "../print";
import { getOrder, getReceipt, listReceipts, receiveGoods, returnToSupplier, reverseReceipt, type Order, type Receipt, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { BuyLines, SupplierPicker, blankLine, isFilled, isStarted } from "./shared";
import { t } from "../i18n";

const SIZE = 50;

/** `startId` is a delivery, `order:<id>` to receive that order, or `new`. */
export function DeliveriesScreen({ startId, ...props }: PurchasingProps) {
  const orderId = startId?.startsWith("order:") ? startId.slice(6) : null;
  const [receiving, setReceiving] = useState<"order" | "free" | null>(orderId ? "order" : startId === "new" ? "free" : null);
  const [id, setId] = useState(orderId || startId === "new" ? null : startId);
  const done = (receipt: Receipt) => { setReceiving(null); setId(receipt.id); props.notify(t("{0} recorded. The goods are in stock.", receipt.number)); };
  if (receiving === "order" && orderId) return <ReceiveOrder {...props} orderId={orderId} onClose={() => props.open("orders", orderId)} onDone={done} />;
  if (receiving) return <ReceiveFree {...props} onClose={() => setReceiving(null)} onDone={done} />;
  if (id) return <ReceiptDetails {...props} id={id} onBack={() => setId(null)} />;
  return <ReceiptList {...props} onOpen={setId} onNew={() => setReceiving("free")} />;
}
type Props = Omit<PurchasingProps, "startId">;

function ReceiptList({ access, onOpen, onNew }: Props & { onOpen: (id: string) => void; onNew: () => void }) {
  const [filter, setFilter] = useState({ search: "", offset: 0 });
  const receipts = useLoad(() => listReceipts({ ...filter, limit: SIZE }), [filter]);
  return <section className="page-stack">
    <PageIntro title={t("Deliveries")} subtitle={t("Goods that arrived from suppliers. Good items go into stock at once; damaged ones are only recorded.")} action={access.can("goods_receipt.post") && <button className="button primary" onClick={onNew}>{t("＋ Record delivery")}</button>} />
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label={t("Search deliveries")} placeholder={t("Number, supplier or reference…")} value={filter.search} onChange={(event) => setFilter({ search: event.target.value, offset: 0 })} /></div>
      <Loaded from={receipts}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Delivery")}</th><th>{t("Supplier")}</th><th>{t("Order")}</th><th>{t("Into")}</th><th>{t("Their reference")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)}</small></td><td>{row.supplierName}</td><td>{row.orderNumber ?? "—"}</td><td>{row.locationName}<small>{row.branchName}</small></td><td>{row.supplierReference || "—"}</td><td>{row.isReversed ? <Pill tone="plain">{t("Reversed")}</Pill> : <Pill tone="good">{t("Received")}</Pill>}</td>
        <td className="row-actions"><button className="table-action" aria-label={t("Open {0}", row.number)} onClick={() => onOpen(row.id)}>{t("Open")}</button></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filter.search ? t("No matching deliveries") : t("No deliveries yet")} text={filter.search ? t("Try another search.") : t("Record goods here when a supplier brings them.")} />}</Loaded></div>
  </section>;
}

function ReceiveOrder({ orderId, onClose, onDone }: Props & { orderId: string; onClose: () => void; onDone: (receipt: Receipt) => void }) {
  const order = useLoad(() => getOrder(orderId), [orderId]);
  return <section className="page-stack"><BackLink onClick={onClose}>{t("Back to the order")}</BackLink><Loaded from={order}>{(data) => <ReceiveOrderForm order={data} onClose={onClose} onDone={onDone} />}</Loaded></section>;
}
function ReceiveOrderForm({ order, onClose, onDone }: { order: Order; onClose: () => void; onDone: (receipt: Receipt) => void }) {
  const [requestId] = useState(newRequestId);
  const [head, setHead] = useState({ supplierReference: "", note: "" });
  const [rows, setRows] = useState(() => Object.fromEntries(order.lines.map((line) => [line.id, { good: line.remainingInUnit !== null && line.remaining !== "0" ? line.remainingInUnit : "", damaged: "", note: "" }])));
  const { busy, failure, submit, errorFor } = useSubmit();
  const change = (id: string, patch: Partial<{ good: string; damaged: string; note: string }>) => setRows((old) => ({ ...old, [id]: { ...old[id]!, ...patch } }));
  const lines = order.lines.filter((line) => rows[line.id]!.good.trim() || rows[line.id]!.damaged.trim());
  const save = () => submit(async () => onDone(await receiveGoods(requestId, {
    orderId: order.id, supplierId: null, locationId: order.locationId, supplierReference: head.supplierReference.trim() || null, note: head.note.trim() || null,
    lines: lines.map((line) => ({ orderLineId: line.id, productUnitId: null, quantity: rows[line.id]!.good.trim() || "0", damaged: rows[line.id]!.damaged.trim() || null, unitCost: null, differenceNote: rows[line.id]!.note.trim() || null })),
  })));
  return <FormPanel title={t("Receive {0}", order.number)} text={t("From {0} into {1}. Count the goods, then correct the numbers below.", order.supplierName, order.locationName)} onClose={onClose}><form className="form-stack" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Still to come")}</th><th>{t("Good")}</th><th>{t("Damaged")}</th><th>{t("Note")}</th></tr></thead><tbody>{order.lines.map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.remainingInUnit !== null ? `${line.remainingInUnit} ${line.unitName}` : `${line.remaining} ${line.baseUnit}`}</td>
      <td><span className="with-unit"><input aria-label={t("Good {0}", line.productName)} inputMode="decimal" value={rows[line.id]!.good} onChange={(event) => change(line.id, { good: event.target.value })} />{line.unitName}</span></td><td><input className="short-input cell-input" aria-label={t("Damaged {0}", line.productName)} inputMode="decimal" value={rows[line.id]!.damaged} onChange={(event) => change(line.id, { damaged: event.target.value })} /></td>
      <td><input className="cell-input" aria-label={t("Note for {0}", line.productName)} maxLength={240} placeholder={rows[line.id]!.damaged.trim() ? t("What is damaged?") : t("Needed if more than ordered")} value={rows[line.id]!.note} onChange={(event) => change(line.id, { note: event.target.value })} /></td></tr>)}</tbody></table></div>
    <div className="employee-form"><Field label={t("Delivery note number (optional)")} error={errorFor("supplierReference")}><input value={head.supplierReference} maxLength={80} onChange={(event) => setHead({ ...head, supplierReference: event.target.value })} /></Field><Field label={t("Note (optional)")} error={errorFor("note")}><input value={head.note} maxLength={500} onChange={(event) => setHead({ ...head, note: event.target.value })} /></Field></div>
    <FormError failure={failure} shown={["supplierReference", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !lines.length}>{busy ? t("Recording…") : t("Put into stock")}</button></div>
  </form></FormPanel>;
}

function ReceiveFree({ access, onClose, onDone }: Props & { onClose: () => void; onDone: (receipt: Receipt) => void }) {
  const lookups = useLoad(async () => { const [locations, products] = await Promise.all([listLocations(), productOptions()]); return { locations: locations.filter((row) => row.isActive), products: products.filter((row) => row.isActive) }; }, []);
  return <section className="page-stack"><BackLink onClick={onClose}>{t("All deliveries")}</BackLink><Loaded from={lookups}>{(data) => data.locations.length && data.products.length ? <ReceiveFreeForm {...data} currency={access.me.currency} seesCost={access.can("cost.view")} onClose={onClose} onDone={onDone} /> : <div className="panel"><Empty title={t("Not ready yet")} text={data.products.length ? t("Add a warehouse or shop under Inventory first.") : t("Add a product under Sales & Products first.")} /></div>}</Loaded></section>;
}
function ReceiveFreeForm({ locations, products, currency, seesCost, onClose, onDone }: { locations: Location[]; products: ProductOption[]; currency: string; seesCost: boolean; onClose: () => void; onDone: (receipt: Receipt) => void }) {
  const [requestId] = useState(newRequestId);
  const [supplier, setSupplier] = useState<Supplier | null>(null);
  const [head, setHead] = useState({ locationId: locations[0]!.id, supplierReference: "", note: "" });
  const [lines, setLines] = useState([blankLine(0)]);
  const { busy, failure, submit, errorFor } = useSubmit();
  const arrived = (line: (typeof lines)[number]) => isFilled(line) || (line.product !== null && line.unitId !== "" && line.damaged.trim() !== "");
  const ready = supplier !== null && lines.some(arrived) && lines.every((line) => arrived(line) || !isStarted(line));
  const save = () => submit(async () => onDone(await receiveGoods(requestId, {
    orderId: null, supplierId: supplier!.id, locationId: head.locationId, supplierReference: head.supplierReference.trim() || null, note: head.note.trim() || null,
    lines: lines.filter(arrived).map((line) => ({ orderLineId: null, productUnitId: line.unitId, quantity: line.quantity.trim() || "0", damaged: line.damaged.trim() || null, unitCost: line.cost.trim() || null, differenceNote: line.note.trim() || null })),
  })));
  return <FormPanel title={t("Record a delivery")} text={t("For goods without a purchase order. To receive an order, open it and choose Receive goods.")} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <Field label={t("Supplier")} error={errorFor("supplierId")}><SupplierPicker value={supplier} onChange={setSupplier} /></Field>
    <Field label={t("Put into")} error={errorFor("locationId")}><select value={head.locationId} onChange={(event) => setHead({ ...head, locationId: event.target.value })}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select></Field>
    <Field label={t("Delivery note number (optional)")} error={errorFor("supplierReference")}><input value={head.supplierReference} maxLength={80} onChange={(event) => setHead({ ...head, supplierReference: event.target.value })} /></Field>
    <Field label={t("Note (optional)")} error={errorFor("note")}><input value={head.note} maxLength={500} onChange={(event) => setHead({ ...head, note: event.target.value })} /></Field>
    <BuyLines delivery lines={lines} onChange={setLines} products={products} currency={currency} seesCost={seesCost} />
    {seesCost && <p className="inline-note">{t("Enter the cost if you know it. Without it, profit for these goods cannot be worked out.")}</p>}
    <FormError failure={failure} shown={["supplierId", "locationId", "supplierReference", "note"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !ready}>{busy ? t("Recording…") : t("Put into stock")}</button></div>
  </form></FormPanel>;
}

function ReceiptDetails({ access, notify, open, id, onBack }: Props & { id: string; onBack: () => void }) {
  const loaded = useLoad(() => getReceipt(id), [id]);
  const [returning, setReturning] = useState(false);
  const [ask, setAsk] = useState<Ask | null>(null);
  return <section className="page-stack"><BackLink onClick={onBack}>{t("All deliveries")}</BackLink>
    <Loaded from={loaded}>{(receipt) => {
      const costs = receipt.lines.some((line) => line.unitCost !== null);
      const billable = !receipt.isReversed && receipt.lines.some((line) => line.toInvoice !== "0");
      const reverse = () => setAsk({ title: t("Reverse {0}?", receipt.number), text: t("Only for a delivery recorded by mistake. The goods leave your stock again. To send real goods back, use Return to supplier."), confirm: t("Reverse delivery"), reason: "required", run: async (reason) => { await reverseReceipt(receipt.id, reason); await loaded.reload(); notify(t("{0} reversed.", receipt.number)); } });
      return <>
        <PageIntro title={receipt.number} subtitle={`${receipt.supplierName} · ${longDate(receipt.businessDate)}`} action={<div className="toolbar-actions no-print"><PrintButton title={t("Delivery {0}", receipt.number)} />{receipt.canReverse && <button className="button secondary" onClick={reverse}>{t("Reverse")}</button>}{receipt.canReturn && <button className="button secondary" onClick={() => setReturning(true)}>{t("Return to supplier")}</button>}
          {billable && access.can("supplier_invoice.record") && <button className="button primary" onClick={() => open("invoices", `receipt:${receipt.id}`)}>{t("Record invoice")}</button>}</div>} />
        {returning && <ReturnForm receipt={receipt} onClose={() => setReturning(false)} onDone={async (text) => { setReturning(false); await loaded.reload(); notify(text); }} />}
        <div className="panel"><div className="panel-heading"><h3>{t("Delivery")}</h3>{receipt.isReversed ? <Pill tone="plain">{t("Reversed")}</Pill> : <Pill tone="good">{t("Received")}</Pill>}</div>
          <Facts items={[[t("Supplier"), receipt.supplierName], [t("Order"), receipt.orderId && <button className="table-action" onClick={() => open("orders", receipt.orderId)}>{receipt.orderNumber}</button>], [t("Put into"), `${receipt.locationName}, ${receipt.branchName}`], [t("Delivery note number"), receipt.supplierReference], [t("Recorded by"), receipt.createdByName], [t("Reversed by"), receipt.reversedByName], [t("Reason"), receipt.reversalReason], [t("Note"), receipt.note]]} />
          <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Into stock")}</th><th className="number">{t("Damaged")}</th><th className="number">{t("Sent back")}</th><th className="number">{t("Not invoiced")}</th>{costs && <th className="number">{t("Cost each")}</th>}</tr></thead><tbody>{receipt.lines.map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.differenceNote || line.sku}</small></td><td className="number">{line.accepted} {line.baseUnit}</td><td className="number">{line.damaged}</td><td className="number">{line.returned}</td><td className="number">{line.toInvoice}</td>{costs && <td className="number">{line.unitCost ?? t("Unknown")}<small>{t("per {0}", line.unitName)}</small></td>}</tr>)}</tbody></table></div></div>
      </>;
    }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}

function ReturnForm({ receipt, onClose, onDone }: { receipt: Receipt; onClose: () => void; onDone: (text: string) => Promise<void> }) {
  const [requestId] = useState(newRequestId);
  const [amounts, setAmounts] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const { busy, failure, submit, errorFor } = useSubmit();
  const lines = receipt.lines.filter((line) => amounts[line.id]?.trim());
  const save = () => submit(async () => {
    const back = await returnToSupplier(requestId, { receiptId: receipt.id, reason: reason.trim(), lines: lines.map((line) => ({ receiptLineId: line.id, quantity: amounts[line.id]!.trim(), inBaseUnits: true })) });
    await onDone(back.creditNumber ? t("{0} recorded. The supplier owes you {1} {2} in credit.", back.number, back.currency, back.creditTotal) : t("{0} recorded.", back.number));
  });
  return <FormPanel title={t("Return to supplier")} text={t("The goods leave your stock now. If they were invoiced, a supplier credit is made.")} onClose={onClose}><form className="form-stack" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Can go back")}</th><th>{t("Send back")}</th></tr></thead><tbody>{receipt.lines.filter((line) => line.returnable !== "0").map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.returnable} {line.baseUnit}</td><td><span className="with-unit"><input aria-label={t("Send back {0}", line.productName)} inputMode="decimal" value={amounts[line.id] ?? ""} onChange={(event) => setAmounts({ ...amounts, [line.id]: event.target.value })} />{line.baseUnit}</span></td></tr>)}</tbody></table></div>
    <Field label={t("Reason")} error={errorFor("reason")}><input required maxLength={240} value={reason} onChange={(event) => setReason(event.target.value)} /></Field>
    <FormError failure={failure} shown={["reason"]} /><div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !lines.length || !reason.trim()}>{busy ? t("Recording…") : t("Send back")}</button></div>
  </form></FormPanel>;
}
