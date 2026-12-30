import { Fragment, useState } from "react";
import { ConfirmDialog, Empty, Loaded, PageIntro, longDate, Pager, Pill, useLoad, type Ask, type Tone } from "../ui";
import {
  approveStockDocument, cancelTransfer, getStockDocument, listBalances, listLocations, listMovements, listStockDocuments, listTransfers, lowStock,
  productOptions, rejectStockDocument, reverseStockDocument, type Location, type ProductOption, type StockDocument, type Transfer,
} from "./api";
import type { Access, ScreenProps } from "../access";
import { PrintButton } from "../print";
import { CountForm, DocumentForm, ReceiveTransferForm, TransferForm } from "./StockForms";

type View = "balances" | "reorder" | "movements" | "entries" | "transfers";
type Action = "opening" | "receipt" | "adjustment" | "count" | "transfer";

const actions: { id: Action; label: string; needs: string }[] = [
  { id: "receipt", label: "Receive stock", needs: "stock.receive" },
  { id: "transfer", label: "Transfer", needs: "stock.transfer" },
  { id: "adjustment", label: "Adjust", needs: "stock.adjust.create" },
  { id: "count", label: "Count", needs: "stock.count" },
  { id: "opening", label: "Opening stock", needs: "stock.opening" },
];
export const documentNames: Record<StockDocument["docType"], string> = { opening: "Opening stock", receipt: "Stock receipt", adjustment: "Adjustment", count: "Stock count" };
const documentStates: Record<StockDocument["status"], [Tone, string]> = { pending: ["wait", "Awaiting approval"], posted: ["good", "Posted"], rejected: ["bad", "Rejected"], reversed: ["plain", "Reversed"] };
const transferStates: Record<Transfer["status"], [Tone, string]> = { in_transit: ["wait", "In transit"], completed: ["good", "Completed"], cancelled: ["bad", "Cancelled"] };
const movementNames: Record<string, string> = {
  opening: "Opening stock", receipt: "Received", sale: "Sold", sale_return: "Customer return", supplier_return: "Returned to supplier",
  transfer_out: "Transfer out", transfer_in: "Transfer in", adjustment: "Adjustment", reversal: "Reversal",
};

export function StockScreen({ access, notify, go, view: startView }: ScreenProps & { view?: string | undefined }) {
  const lookups = useLoad(async () => {
    const seesPlaces = access.can("warehouse.view") || access.can("warehouse.manage") || access.can("stock.view");
    const [locations, products] = await Promise.all([seesPlaces ? listLocations() : [], access.can("product.view") ? productOptions() : []]);
    return { locations, products };
  }, []);
  const [view, setView] = useState<View>(startView === "entries" || startView === "transfers" || startView === "movements" || startView === "reorder" ? startView : "balances");
  const [action, setAction] = useState<Action | null>(null);
  // Changing the number re-reads whichever list is open after a posting.
  const [revision, setRevision] = useState(0);
  const changed = (text: string) => { setRevision((old) => old + 1); notify(text); };
  const views: [View, string, boolean][] = [
    ["balances", "On hand", access.can("stock.view")], ["reorder", "To buy again", access.can("stock.view")], ["movements", "Movement history", access.can("stock.view")],
    ["entries", "Entries & approvals", access.can("stock.view") || access.can("stock.adjust.approve")], ["transfers", "Transfers", access.can("stock.view") || access.can("stock.transfer")],
  ];
  const visible = views.filter(([, , allowed]) => allowed);
  const current = visible.some(([id]) => id === view) ? view : visible[0]?.[0];

  return <section className="page-stack">
    <PageIntro title="Stock" subtitle="Every change is a permanent movement. Mistakes are corrected with a reversal, never by editing." />
    <Loaded from={lookups}>{({ locations, products }) => {
      const usable = locations.filter((row) => row.isActive);
      const ready = usable.length > 0 && products.length > 0;
      const close = () => setAction(null);
      const saved = (next: View) => (text: string) => { setAction(null); setView(next); changed(text); };
      return <>
        {ready ? <div className="action-bar" role="group" aria-label="Stock actions">{actions.filter((item) => access.can(item.needs)).map((item) => <button key={item.id} className={item.id === "receipt" ? "button primary" : "button secondary"} aria-pressed={action === item.id} onClick={() => setAction(action === item.id ? null : item.id)}>{item.label}</button>)}</div>
          : <p className="inline-note">{products.length ? "Add a warehouse or shop floor under Warehouses & locations before recording stock." : "Add a product under Products, and a location under Warehouses & locations, before recording stock."}</p>}
        {action && action !== "count" && action !== "transfer" && <DocumentForm key={action} docType={action} locations={usable} products={products} isOwner={access.me.isOwner} currency={access.me.currency} onClose={close} onSaved={saved("entries")} />}
        {action === "count" && <CountForm locations={usable} products={products} isOwner={access.me.isOwner} onClose={close} onSaved={saved("entries")} />}
        {action === "transfer" && <TransferForm locations={usable} products={products} onClose={close} onSaved={saved("transfers")} />}
        {current && <div className="panel">
          <div className="segmented" role="tablist" aria-label="Stock views">{visible.map(([id, label]) => <button key={id} role="tab" aria-selected={id === current} className={id === current ? "selected" : ""} onClick={() => setView(id)}>{label}</button>)}</div>
          {current === "balances" && <Balances key={revision} locations={locations} />}
          {current === "reorder" && <Reorder key={revision} go={go} canBuy={access.can("purchase.create")} />}
          {current === "movements" && <Movements key={revision} locations={locations} products={products} />}
          {current === "entries" && <Entries key={revision} locations={locations} access={access} changed={changed} />}
          {current === "transfers" && <Transfers key={revision} changed={changed} />}
        </div>}
      </>;
    }}</Loaded>
  </section>;
}

function LocationFilter({ locations, value, onChange }: { locations: Location[]; value: string; onChange: (id: string) => void }) {
  return <select className="search-input" aria-label="Location filter" value={value} onChange={(event) => onChange(event.target.value)}><option value="">All locations</option>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select>;
}

function Balances({ locations }: { locations: Location[] }) {
  const [locationId, setLocationId] = useState("");
  const [search, setSearch] = useState("");
  const [byProduct, setByProduct] = useState(false);
  const balances = useLoad(() => listBalances({ locationId, search, byProduct }), [locationId, search, byProduct]);
  return <>
    <div className="filter-row"><input className="search-input" aria-label="Search stock" placeholder="Search name or SKU…" value={search} onChange={(event) => setSearch(event.target.value)} /><LocationFilter locations={locations} value={locationId} onChange={setLocationId} /><label className="check-row"><input type="checkbox" checked={byProduct} onChange={(event) => setByProduct(event.target.checked)} /> Total per product</label></div>
    <Loaded from={balances}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Product</th>{!byProduct && <th>Location</th>}<th className="number">On hand</th></tr></thead><tbody>{page.items.map((row) => <tr key={`${row.productId}-${row.locationId ?? "all"}`}>
      <td><strong>{row.productName}</strong><small>{row.sku}{row.productActive ? "" : " · inactive"}</small></td>{!byProduct && <td>{row.locationName}<small>{row.branchName}</small></td>}<td className="number"><strong>{row.onHand} {row.unit}</strong>{row.equivalent && <small>{row.equivalent}</small>}</td>
    </tr>)}</tbody></table></div>{page.hasMore && <p className="inline-note table-note">Showing the first {page.items.length}. Search or choose a location to narrow the list.</p>}</>
      : <Empty title="No stock to show" text={search || locationId ? "Nothing matches these filters." : "Record opening stock or a receipt to see balances here."} />}</Loaded>
  </>;
}

/** Products at or below the level set on each product. */
function Reorder({ go, canBuy }: { go: ScreenProps["go"]; canBuy: boolean }) {
  const low = useLoad(lowStock, []);
  return <Loaded from={low}>{(rows) => rows.length ? <>
    <div className="filter-row no-print"><p className="empty-inline">All your locations together, emptiest first.</p><PrintButton title="To buy again" />{canBuy && <button className="button primary" onClick={() => go({ page: "purchasing", tab: "orders", id: "new" })}>New purchase order</button>}</div>
    <div className="table-wrap"><table><thead><tr><th>Product</th><th className="number">On hand</th><th className="number">Buy again at</th><th className="number">Already ordered</th></tr></thead><tbody>{rows.map((row) => <tr key={row.productId}><td><button className="table-action name" onClick={() => go({ page: "sales", tab: "products", id: row.productId })}>{row.productName}</button><small>{row.sku}</small></td><td className="number"><strong>{row.onHand} {row.unit}</strong></td><td className="number">{row.reorderLevel}</td><td className="number">{row.onOrder === "0" ? "—" : row.onOrder}</td></tr>)}</tbody></table></div></>
    : <Empty title="Nothing to buy again" text="Open a product and fill in “Buy again when stock falls to”. It is listed here when stock reaches that level." />}</Loaded>;
}

const PAGE = 50;

function Movements({ locations, products }: { locations: Location[]; products: ProductOption[] }) {
  const [filter, setFilter] = useState({ locationId: "", productId: "", offset: 0 });
  const movements = useLoad(() => listMovements({ ...filter, limit: PAGE }), [filter]);
  return <>
    <div className="filter-row"><LocationFilter locations={locations} value={filter.locationId} onChange={(locationId) => setFilter({ ...filter, locationId, offset: 0 })} /><select className="search-input" aria-label="Product filter" value={filter.productId} onChange={(event) => setFilter({ ...filter, productId: event.target.value, offset: 0 })}><option value="">All products</option>{products.map((row) => <option key={row.id} value={row.id}>{row.sku} · {row.name}</option>)}</select></div>
    <Loaded from={movements}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>When</th><th>Movement</th><th>Product</th><th>Location</th><th className="number">Change</th><th>Source</th><th>By</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
      <td>{row.localTime}</td><td><strong>{movementNames[row.movementType] ?? row.movementType}</strong>{row.isReversed && <small>Later reversed</small>}</td><td>{row.productName}<small>{row.sku}</small></td><td>{row.locationName}</td>
      <td className={`number ${row.quantity.startsWith("-") ? "change-out" : "change-in"}`}><strong>{row.quantity.startsWith("-") ? row.quantity.replace("-", "−") : `+${row.quantity}`} {row.unit}</strong></td><td>{row.sourceNumber}</td><td>{row.actorName}</td>
    </tr>)}</tbody></table></div><Pager offset={filter.offset} size={PAGE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></> : <Empty title="No movements" text="Posted stock changes appear here." />}</Loaded>
  </>;
}

function Entries({ locations, access, changed }: { locations: Location[]; access: Access; changed: (text: string) => void }) {
  const [filter, setFilter] = useState({ status: "", locationId: "" });
  const [openId, setOpenId] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const documents = useLoad(() => listStockDocuments(filter), [filter]);
  return <>
    <div className="filter-row"><LocationFilter locations={locations} value={filter.locationId} onChange={(locationId) => setFilter({ ...filter, locationId })} /><select className="search-input" aria-label="Status filter" value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="">Any status</option><option value="pending">Awaiting approval</option><option value="posted">Posted</option><option value="rejected">Rejected</option><option value="reversed">Reversed</option></select></div>
    <Loaded from={documents}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>Entry</th><th>Location</th><th>Date</th><th>Recorded by</th><th>Status</th><th /></tr></thead><tbody>{rows.map((row) => {
      const [tone, label] = documentStates[row.status];
      return <Fragment key={row.id}><tr>
        <td><strong>{row.number}</strong><small>{documentNames[row.docType]} · {row.lineCount} {row.lineCount === 1 ? "line" : "lines"}</small></td><td>{row.locationName}</td><td>{longDate(row.businessDate)}</td><td>{row.createdByName}</td><td><Pill tone={tone}>{label}</Pill></td>
        <td className="row-actions"><button className="table-action" aria-expanded={openId === row.id} aria-label={`${openId === row.id ? "Close" : "Details"} ${row.number}`} onClick={() => setOpenId(openId === row.id ? null : row.id)}>{openId === row.id ? "Close" : "Details"}</button>
          {row.canApprove && <button className="table-action" onClick={() => setAsk({ title: `Approve ${row.number}?`, text: "The change posts to stock now.", confirm: "Approve and post", reason: "optional", run: async (note) => { await approveStockDocument(row.id, note || null); changed(`${row.number} approved and posted.`); } })}>Approve</button>}
          {row.canReject && <button className="table-action" onClick={() => setAsk({ title: `Reject ${row.number}?`, text: "Stock does not change. The request stays in history.", confirm: "Reject", reason: "required", run: async (note) => { await rejectStockDocument(row.id, note); changed(`${row.number} rejected.`); } })}>Reject</button>}
          {row.canReverse && <button className="table-action" onClick={() => setAsk({ title: `Reverse ${row.number}?`, text: "Posts the opposite movements. The original entry and the reversal both stay in history. Record a new entry afterwards if a corrected one is needed.", confirm: "Reverse entry", reason: "required", run: async (reason) => { await reverseStockDocument(row.id, reason); changed(`${row.number} reversed.`); } })}>Reverse</button>}</td>
      </tr>{openId === row.id && <tr className="detail-row"><td colSpan={6}><DocumentDetails id={row.id} currency={access.me.currency} /></td></tr>}</Fragment>;
    })}</tbody></table></div> : <Empty title="No entries" text="Opening stock, receipts, adjustments and counts appear here." />}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </>;
}

function DocumentDetails({ id, currency }: { id: string; currency: string }) {
  const document = useLoad(() => getStockDocument(id), [id]);
  return <Loaded from={document}>{(row) => {
    const count = row.docType === "count";
    const cost = row.lines.some((line) => line.unitCost !== null);
    return <div className="record">
      <dl className="detail-list">
        {row.supplierName && <div><dt>Supplier</dt><dd>{row.supplierName}</dd></div>}{row.reference && <div><dt>Reference</dt><dd>{row.reference}</dd></div>}{row.reason && <div><dt>Reason</dt><dd>{row.reason}</dd></div>}
        {row.decidedByName && <div><dt>{row.status === "rejected" ? "Rejected by" : "Approved by"}</dt><dd>{row.decidedByName}{row.decisionNote ? ` · ${row.decisionNote}` : ""}</dd></div>}
        {row.reversedByName && <div><dt>Reversed by</dt><dd>{row.reversedByName} · {row.reversalReason}</dd></div>}
      </dl>
      <table><thead><tr><th>Product</th><th className="number">{count ? "Counted" : "Entered"}</th>{count && <th className="number">Expected</th>}<th className="number">{count ? "Difference" : "Stock change"}</th>{cost && <th className="number">Unit cost</th>}</tr></thead><tbody>{row.lines.map((line, index) => <tr key={index}>
        <td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.enteredQuantity} {line.unitName}</td>{count && <td className="number">{line.expected} {line.baseUnit}</td>}<td className="number">{line.quantity} {line.baseUnit}</td>{cost && <td className="number">{line.unitCost ? `${currency} ${line.unitCost}` : "—"}</td>}
      </tr>)}</tbody></table>
    </div>;
  }}</Loaded>;
}

function Transfers({ changed }: { changed: (text: string) => void }) {
  const transfers = useLoad(listTransfers, []);
  const [open, setOpen] = useState<{ id: string; receiving: boolean } | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  return <><Loaded from={transfers}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>Transfer</th><th>From → to</th><th>Date</th><th>Dispatched by</th><th>Status</th><th /></tr></thead><tbody>{rows.map((row) => {
    const [tone, label] = transferStates[row.status];
    const shown = open?.id === row.id ? open : null;
    return <Fragment key={row.id}><tr>
      <td><strong>{row.number}</strong><small>{row.lines.length} {row.lines.length === 1 ? "line" : "lines"}</small></td><td>{row.fromLocationName} → {row.toLocationName}</td><td>{longDate(row.businessDate)}</td><td>{row.createdByName}</td><td><Pill tone={tone}>{label}</Pill>{row.hasDiscrepancy && <small>With discrepancy</small>}</td>
      <td className="row-actions"><button className="table-action" aria-expanded={!!shown && !shown.receiving} onClick={() => setOpen(shown && !shown.receiving ? null : { id: row.id, receiving: false })}>{shown && !shown.receiving ? "Close" : "Details"}</button>
        {row.canReceive && <button className="table-action" onClick={() => setOpen({ id: row.id, receiving: true })}>Receive</button>}
        {row.canCancel && <button className="table-action" onClick={() => setAsk({ title: `Cancel ${row.number}?`, text: `The stock returns to ${row.fromLocationName}.`, confirm: "Cancel transfer", reason: "required", run: async (reason) => { await cancelTransfer(row.id, reason); changed(`${row.number} cancelled.`); } })}>Cancel</button>}</td>
    </tr>{shown && <tr className="detail-row"><td colSpan={6}>{shown.receiving ? <ReceiveTransferForm transfer={row} onClose={() => setOpen(null)} onSaved={changed} /> : <TransferDetails transfer={row} />}</td></tr>}</Fragment>;
  })}</tbody></table></div> : <Empty title="No transfers" text="Stock moved between locations appears here until and after it arrives." />}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</>;
}

function TransferDetails({ transfer }: { transfer: Transfer }) {
  return <div className="record">
    {(transfer.reason || transfer.reference || transfer.cancelReason) && <dl className="detail-list">{transfer.reference && <div><dt>Reference</dt><dd>{transfer.reference}</dd></div>}{transfer.reason && <div><dt>Reason</dt><dd>{transfer.reason}</dd></div>}{transfer.cancelReason && <div><dt>Cancelled because</dt><dd>{transfer.cancelReason}</dd></div>}</dl>}
    <table><thead><tr><th>Product</th><th className="number">Dispatched</th><th className="number">Received</th><th className="number">Damaged</th><th className="number">Short</th><th className="number">In transit</th></tr></thead><tbody>{transfer.lines.map((line) => <tr key={line.id}>
      <td><strong>{line.productName}</strong><small>{line.discrepancyReasons.length ? line.discrepancyReasons.join("; ") : line.sku}</small></td><td className="number">{line.quantity} {line.baseUnit}<small>{line.enteredQuantity} {line.unitName}</small></td><td className="number">{line.received}</td><td className="number">{line.damaged}</td><td className="number">{line.short}</td><td className="number">{transfer.status === "cancelled" ? "0" : line.outstanding}</td>
    </tr>)}</tbody></table>
  </div>;
}
