import { useState } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Pager, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listLocations, newRequestId, productOptions, type Location, type ProductOption } from "../operations/api";
import { PrintButton } from "../print";
import { approveOrder, endOrder, getOrder, getSupplier, listOrders, saveOrder, type Order, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { BuyLines, OrderState, SupplierPicker, blankLine, isFilled, isStarted, type BuyLine } from "./shared";
import { t } from "../i18n";

const SIZE = 50;

export function OrdersScreen({ startId, ...props }: PurchasingProps) {
  const [id, setId] = useState(startId === "new" ? null : startId);
  const [editing, setEditing] = useState<Order | "new" | null>(startId === "new" ? "new" : null);
  if (editing) return <OrderEditor {...props} order={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={(order) => { setEditing(null); setId(order.id); props.notify(t("{0} saved as a draft.", order.number)); }} />;
  if (id) return <OrderDetails {...props} id={id} onBack={() => setId(null)} onEdit={setEditing} />;
  return <OrderList {...props} onOpen={setId} onNew={() => setEditing("new")} />;
}

function OrderList({ access, onOpen, onNew }: Omit<PurchasingProps, "startId"> & { onOpen: (id: string) => void; onNew: () => void }) {
  const [filter, setFilter] = useState({ search: "", status: "", offset: 0 });
  const orders = useLoad(() => listOrders({ ...filter, limit: SIZE }), [filter]);
  const filtered = filter.search !== "" || filter.status !== "";
  return <section className="page-stack">
    <PageIntro title={t("Purchase orders")} subtitle={t("What you asked suppliers to bring. An order changes no stock and no money until goods arrive.")} action={access.can("purchase.create") && <button className="button primary" onClick={onNew}>{t("＋ New order")}</button>} />
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label={t("Search orders")} placeholder={t("Number, supplier or note…")} value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value, offset: 0 })} />
      <select className="search-input" aria-label={t("Order status")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value, offset: 0 })}><option value="">{t("All orders")}</option><option value="draft">{t("Drafts")}</option><option value="approved">{t("Approved")}</option><option value="closed">{t("Closed")}</option><option value="cancelled">{t("Cancelled")}</option></select></div>
      <Loaded from={orders}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Order")}</th><th>{t("Supplier")}</th><th>{t("Deliver to")}</th><th>{t("Expected")}</th><th className="number">{t("Total")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)}</small></td><td>{row.supplierName}</td><td>{row.locationName}<small>{row.branchName}</small></td><td>{row.expectedDate ? longDate(row.expectedDate) : "—"}</td><td className="number">{row.total ?? "—"}</td><td><OrderState order={row} /></td>
        <td className="row-actions"><button className="table-action" aria-label={t("Open {0}", row.number)} onClick={() => onOpen(row.id)}>{t("Open")}</button></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filtered ? t("No matching orders") : t("No purchase orders yet")} text={filtered ? t("Change the search or the status.") : t("Orders are optional. A delivery can also be recorded without one.")} />}</Loaded></div>
  </section>;
}

function OrderDetails({ access, notify, open, id, onBack, onEdit }: Omit<PurchasingProps, "startId"> & { id: string; onBack: () => void; onEdit: (order: Order) => void }) {
  const loaded = useLoad(() => getOrder(id), [id]);
  const [ask, setAsk] = useState<Ask | null>(null);
  return <section className="page-stack"><BackLink onClick={onBack}>{t("All orders")}</BackLink>
    <Loaded from={loaded}>{(order) => {
      const ref = { id: order.id, version: order.version };
      const costs = order.lines.some((line) => line.unitCost !== null);
      const approve = () => setAsk({ title: t("Approve {0}?", order.number), text: t("Prices and quantities cannot be changed afterwards. Send the order to the supplier when it is approved."), confirm: t("Approve order"), reason: "none", run: async () => { await approveOrder(ref); await loaded.reload(); notify(t("{0} approved.", order.number)); } });
      const end = () => setAsk({ title: order.canCancel ? t("Cancel {0}?", order.number) : t("Close {0}?", order.number), text: order.canCancel ? t("Nothing has arrived on it. It stays in your records.") : t("What has not arrived is no longer expected."), confirm: order.canCancel ? t("Cancel order") : t("Close order"), reason: "required", run: async (reason) => { await endOrder(ref, reason); await loaded.reload(); notify(order.canCancel ? t("{0} cancelled.", order.number) : t("{0} closed.", order.number)); } });
      return <>
        <PageIntro title={order.number} subtitle={`${order.supplierName} · ${longDate(order.businessDate)}`} action={<div className="toolbar-actions no-print"><PrintButton title={t("Purchase order {0}", order.number)} />
          {(order.canCancel || order.canClose) && <button className="button secondary" onClick={end}>{order.canCancel ? t("Cancel order") : t("Close order")}</button>}{order.canEdit && <button className="button secondary" onClick={() => onEdit(order)}>{t("Edit draft")}</button>}
          {order.canApprove && <button className="button primary" onClick={approve}>{t("Approve")}</button>}{order.canReceive && <button className="button primary" onClick={() => open("deliveries", `order:${order.id}`)}>{t("Receive goods")}</button>}</div>} />
        <div className="panel"><div className="panel-heading"><h3>{t("Order")}</h3><OrderState order={order} /></div>
          <Facts items={[[t("Supplier"), order.supplierName], [t("Deliver to"), `${order.locationName}, ${order.branchName}`], [t("Expected"), order.expectedDate && longDate(order.expectedDate)], [t("Total"), order.total && `${order.currency} ${order.total}`], [t("Prepared by"), order.createdByName], [t("Approved by"), order.approvedByName], [t("Ended by"), order.endedByName], [t("Reason"), order.endReason], [t("Note"), order.note]]} />
          <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("Ordered")}</th><th className="number">{t("Received")}</th><th className="number">{t("Still to come")}</th>{costs && <><th className="number">{t("Cost each")}</th><th className="number">{t("Total")}</th></>}</tr></thead><tbody>{order.lines.map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.quantity} {line.unitName}</td><td className="number">{line.received} {line.baseUnit}{line.damaged !== "0" && <small>{t("{0} damaged", line.damaged)}</small>}</td><td className="number">{line.remainingInUnit !== null ? `${line.remainingInUnit} ${line.unitName}` : `${line.remaining} ${line.baseUnit}`}</td>{costs && <><td className="number">{line.unitCost ?? "—"}</td><td className="number">{line.total ?? "—"}</td></>}</tr>)}</tbody></table></div></div>
        {order.status === "draft" && !order.canApprove && <p className="inline-note">{access.can("purchase.approve") ? t("Someone other than the person who prepared this order approves it, unless it is the owner.") : t("This order is waiting for someone who may approve purchases.")}</p>}
      </>;
    }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}

function OrderEditor({ access, order, onClose, onSaved }: Omit<PurchasingProps, "startId"> & { order: Order | null; onClose: () => void; onSaved: (order: Order) => void }) {
  const lookups = useLoad(async () => {
    const [locations, products, supplier] = await Promise.all([listLocations(), productOptions(), order ? getSupplier(order.supplierId) : null]);
    return { locations: locations.filter((row) => row.isActive), products: products.filter((row) => row.isActive), supplier };
  }, [order?.id]);
  return <section className="page-stack"><BackLink onClick={onClose}>{t("Back")}</BackLink>
    <Loaded from={lookups}>{(data) => data.locations.length && data.products.length ? <OrderForm {...data} currency={access.me.currency} order={order} onClose={onClose} onSaved={onSaved} /> : <div className="panel"><Empty title={t("Not ready yet")} text={data.products.length ? t("Add a warehouse or shop under Inventory first.") : t("Add a product under Sales & Products first.")} /></div>}</Loaded></section>;
}

function OrderForm({ locations, products, supplier: startSupplier, currency, order, onClose, onSaved }: { locations: Location[]; products: ProductOption[]; supplier: Supplier | null; currency: string; order: Order | null; onClose: () => void; onSaved: (order: Order) => void }) {
  const [requestId] = useState(newRequestId);
  const [supplier, setSupplier] = useState(startSupplier);
  const [head, setHead] = useState({ locationId: order?.locationId ?? locations[0]!.id, expectedDate: order?.expectedDate ?? "", note: order?.note ?? "" });
  const [lines, setLines] = useState<BuyLine[]>(() => order ? order.lines.map((line, key) => ({ ...blankLine(key), product: products.find((row) => row.id === line.productId) ?? null, unitId: line.productUnitId, quantity: line.quantity, cost: line.unitCost ?? "" })) : [blankLine(0)]);
  const { busy, failure, submit, errorFor } = useSubmit();
  const unfinished = lines.some((line) => isStarted(line) && !(isFilled(line) && line.cost.trim()));
  const ready = supplier !== null && !unfinished && lines.some(isFilled);
  const save = () => submit(async () => onSaved(await saveOrder(requestId, order ? { id: order.id, version: order.version } : null, {
    supplierId: supplier!.id, locationId: head.locationId, expectedDate: head.expectedDate || null, note: head.note.trim() || null,
    lines: lines.filter(isFilled).map((line) => ({ productUnitId: line.unitId, quantity: line.quantity.trim(), unitCost: line.cost.trim() })),
  })));
  return <FormPanel title={order ? t("Edit {0}", order.number) : t("New purchase order")} text={t("Saved as a draft. Nothing is ordered until it is approved.")} onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <Field label={t("Supplier")} error={errorFor("supplierId")}><SupplierPicker value={supplier} onChange={setSupplier} /></Field>
    <Field label={t("Deliver to")} error={errorFor("locationId")}><select value={head.locationId} onChange={(event) => setHead({ ...head, locationId: event.target.value })}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select></Field>
    <Field label={t("Expected date (optional)")} error={errorFor("expectedDate")}><input type="date" value={head.expectedDate} onChange={(event) => setHead({ ...head, expectedDate: event.target.value })} /></Field>
    <Field label={t("Note (optional)")} error={errorFor("note")}><input value={head.note} maxLength={500} onChange={(event) => setHead({ ...head, note: event.target.value })} /></Field>
    <BuyLines lines={lines} onChange={setLines} products={products} currency={currency} seesCost />
    <FormError failure={failure} shown={["supplierId", "locationId", "expectedDate", "note"]} />
    <div className="form-actions">{unfinished && <span className="empty-inline">{t("Each line needs a product, quantity and cost.")}</span>}<button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy || !ready}>{busy ? t("Saving…") : t("Save draft")}</button></div>
  </form></FormPanel>;
}
