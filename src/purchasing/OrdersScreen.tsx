import { useState } from "react";
import { BackLink, ConfirmDialog, Empty, Facts, Field, FormError, FormPanel, Loaded, PageIntro, Pager, longDate, useLoad, useSubmit, type Ask } from "../ui";
import { listLocations, newRequestId, productOptions, type Location, type ProductOption } from "../operations/api";
import { PrintButton } from "../print";
import { approveOrder, endOrder, getOrder, getSupplier, listOrders, saveOrder, type Order, type Supplier } from "./api";
import type { PurchasingProps } from "./PurchasingModule";
import { BuyLines, OrderState, SupplierPicker, blankLine, isFilled, isStarted, type BuyLine } from "./shared";

const SIZE = 50;

export function OrdersScreen({ startId, ...props }: PurchasingProps) {
  const [id, setId] = useState(startId === "new" ? null : startId);
  const [editing, setEditing] = useState<Order | "new" | null>(startId === "new" ? "new" : null);
  if (editing) return <OrderEditor {...props} order={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={(order) => { setEditing(null); setId(order.id); props.notify(`${order.number} saved as a draft.`); }} />;
  if (id) return <OrderDetails {...props} id={id} onBack={() => setId(null)} onEdit={setEditing} />;
  return <OrderList {...props} onOpen={setId} onNew={() => setEditing("new")} />;
}

function OrderList({ access, onOpen, onNew }: Omit<PurchasingProps, "startId"> & { onOpen: (id: string) => void; onNew: () => void }) {
  const [filter, setFilter] = useState({ search: "", status: "", offset: 0 });
  const orders = useLoad(() => listOrders({ ...filter, limit: SIZE }), [filter]);
  const filtered = filter.search !== "" || filter.status !== "";
  return <section className="page-stack">
    <PageIntro title="Purchase orders" subtitle="What you asked suppliers to bring. An order changes no stock and no money until goods arrive." action={access.can("purchase.create") && <button className="button primary" onClick={onNew}>＋ New order</button>} />
    <div className="panel"><div className="filter-row"><input className="search-input" type="search" aria-label="Search orders" placeholder="Number, supplier or note…" value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value, offset: 0 })} />
      <select className="search-input" aria-label="Order status" value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value, offset: 0 })}><option value="">All orders</option><option value="draft">Drafts</option><option value="approved">Approved</option><option value="closed">Closed</option><option value="cancelled">Cancelled</option></select></div>
      <Loaded from={orders}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Order</th><th>Supplier</th><th>Deliver to</th><th>Expected</th><th className="number">Total</th><th>Status</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.number}</strong><small>{longDate(row.businessDate)}</small></td><td>{row.supplierName}</td><td>{row.locationName}<small>{row.branchName}</small></td><td>{row.expectedDate ? longDate(row.expectedDate) : "—"}</td><td className="number">{row.total ?? "—"}</td><td><OrderState order={row} /></td>
        <td className="row-actions"><button className="table-action" aria-label={`Open ${row.number}`} onClick={() => onOpen(row.id)}>Open</button></td></tr>)}</tbody></table></div><Pager offset={filter.offset} size={SIZE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></>
        : <Empty title={filtered ? "No matching orders" : "No purchase orders yet"} text={filtered ? "Change the search or the status." : "Orders are optional. A delivery can also be recorded without one."} />}</Loaded></div>
  </section>;
}

function OrderDetails({ access, notify, open, id, onBack, onEdit }: Omit<PurchasingProps, "startId"> & { id: string; onBack: () => void; onEdit: (order: Order) => void }) {
  const loaded = useLoad(() => getOrder(id), [id]);
  const [ask, setAsk] = useState<Ask | null>(null);
  return <section className="page-stack"><BackLink onClick={onBack}>All orders</BackLink>
    <Loaded from={loaded}>{(order) => {
      const ref = { id: order.id, version: order.version };
      const costs = order.lines.some((line) => line.unitCost !== null);
      const approve = () => setAsk({ title: `Approve ${order.number}?`, text: "Prices and quantities cannot be changed afterwards. Send the order to the supplier when it is approved.", confirm: "Approve order", reason: "none", run: async () => { await approveOrder(ref); await loaded.reload(); notify(`${order.number} approved.`); } });
      const end = () => setAsk({ title: order.canCancel ? `Cancel ${order.number}?` : `Close ${order.number}?`, text: order.canCancel ? "Nothing has arrived on it. It stays in your records." : "What has not arrived is no longer expected.", confirm: order.canCancel ? "Cancel order" : "Close order", reason: "required", run: async (reason) => { await endOrder(ref, reason); await loaded.reload(); notify(order.canCancel ? `${order.number} cancelled.` : `${order.number} closed.`); } });
      return <>
        <PageIntro title={order.number} subtitle={`${order.supplierName} · ${longDate(order.businessDate)}`} action={<div className="toolbar-actions no-print"><PrintButton title={`Purchase order ${order.number}`} />
          {(order.canCancel || order.canClose) && <button className="button secondary" onClick={end}>{order.canCancel ? "Cancel order" : "Close order"}</button>}{order.canEdit && <button className="button secondary" onClick={() => onEdit(order)}>Edit draft</button>}
          {order.canApprove && <button className="button primary" onClick={approve}>Approve</button>}{order.canReceive && <button className="button primary" onClick={() => open("deliveries", `order:${order.id}`)}>Receive goods</button>}</div>} />
        <div className="panel"><div className="panel-heading"><h3>Order</h3><OrderState order={order} /></div>
          <Facts items={[["Supplier", order.supplierName], ["Deliver to", `${order.locationName}, ${order.branchName}`], ["Expected", order.expectedDate && longDate(order.expectedDate)], ["Total", order.total && `${order.currency} ${order.total}`], ["Prepared by", order.createdByName], ["Approved by", order.approvedByName], ["Ended by", order.endedByName], ["Reason", order.endReason], ["Note", order.note]]} />
          <div className="table-wrap"><table><thead><tr><th>Product</th><th className="number">Ordered</th><th className="number">Received</th><th className="number">Still to come</th>{costs && <><th className="number">Cost each</th><th className="number">Total</th></>}</tr></thead><tbody>{order.lines.map((line) => <tr key={line.id}><td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.quantity} {line.unitName}</td><td className="number">{line.received} {line.baseUnit}{line.damaged !== "0" && <small>{line.damaged} damaged</small>}</td><td className="number">{line.remainingInUnit !== null ? `${line.remainingInUnit} ${line.unitName}` : `${line.remaining} ${line.baseUnit}`}</td>{costs && <><td className="number">{line.unitCost ?? "—"}</td><td className="number">{line.total ?? "—"}</td></>}</tr>)}</tbody></table></div></div>
        {order.status === "draft" && !order.canApprove && <p className="inline-note">{access.can("purchase.approve") ? "Someone other than the person who prepared this order approves it, unless it is the owner." : "This order is waiting for someone who may approve purchases."}</p>}
      </>;
    }}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</section>;
}

function OrderEditor({ access, order, onClose, onSaved }: Omit<PurchasingProps, "startId"> & { order: Order | null; onClose: () => void; onSaved: (order: Order) => void }) {
  const lookups = useLoad(async () => {
    const [locations, products, supplier] = await Promise.all([listLocations(), productOptions(), order ? getSupplier(order.supplierId) : null]);
    return { locations: locations.filter((row) => row.isActive), products: products.filter((row) => row.isActive), supplier };
  }, [order?.id]);
  return <section className="page-stack"><BackLink onClick={onClose}>Back</BackLink>
    <Loaded from={lookups}>{(data) => data.locations.length && data.products.length ? <OrderForm {...data} currency={access.me.currency} order={order} onClose={onClose} onSaved={onSaved} /> : <div className="panel"><Empty title="Not ready yet" text={data.products.length ? "Add a warehouse or shop under Inventory first." : "Add a product under Sales & Products first."} /></div>}</Loaded></section>;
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
  return <FormPanel title={order ? `Edit ${order.number}` : "New purchase order"} text="Saved as a draft. Nothing is ordered until it is approved." onClose={onClose}><form className="employee-form" onSubmit={(event) => { event.preventDefault(); void save(); }}>
    <Field label="Supplier" error={errorFor("supplierId")}><SupplierPicker value={supplier} onChange={setSupplier} /></Field>
    <Field label="Deliver to" error={errorFor("locationId")}><select value={head.locationId} onChange={(event) => setHead({ ...head, locationId: event.target.value })}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select></Field>
    <Field label="Expected date (optional)" error={errorFor("expectedDate")}><input type="date" value={head.expectedDate} onChange={(event) => setHead({ ...head, expectedDate: event.target.value })} /></Field>
    <Field label="Note (optional)" error={errorFor("note")}><input value={head.note} maxLength={500} onChange={(event) => setHead({ ...head, note: event.target.value })} /></Field>
    <BuyLines lines={lines} onChange={setLines} products={products} currency={currency} seesCost />
    <FormError failure={failure} shown={["supplierId", "locationId", "expectedDate", "note"]} />
    <div className="form-actions">{unfinished && <span className="empty-inline">Each line needs a product, quantity and cost.</span>}<button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy || !ready}>{busy ? "Saving…" : "Save draft"}</button></div>
  </form></FormPanel>;
}
