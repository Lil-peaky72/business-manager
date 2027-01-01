import { Fragment, useState } from "react";
import { ConfirmDialog, Empty, Loaded, PageIntro, longDate, Pager, Pill, useLoad, type Ask, type Tone } from "../ui";
import {
  approveStockDocument, cancelTransfer, getStockDocument, listBalances, listLocations, listMovements, listStockDocuments, listTransfers, lowStock,
  productOptions, rejectStockDocument, reverseStockDocument, type Location, type ProductOption, type StockDocument, type Transfer,
} from "./api";
import type { Access, ScreenProps } from "../access";
import { PrintButton } from "../print";
import { CountForm, DocumentForm, ReceiveTransferForm, TransferForm } from "./StockForms";
import { t } from "../i18n";

type View = "balances" | "reorder" | "movements" | "entries" | "transfers";
type Action = "opening" | "receipt" | "adjustment" | "count" | "transfer";

const actions: { id: Action; label: string; needs: string }[] = [
  { id: "receipt", label: t("Receive stock"), needs: "stock.receive" },
  { id: "transfer", label: t("Transfer"), needs: "stock.transfer" },
  { id: "adjustment", label: t("Adjust"), needs: "stock.adjust.create" },
  { id: "count", label: t("Count"), needs: "stock.count" },
  { id: "opening", label: t("Opening stock"), needs: "stock.opening" },
];
export const documentNames: Record<StockDocument["docType"], string> = { opening: t("Opening stock"), receipt: t("Stock receipt"), adjustment: t("Adjustment"), count: t("Stock count") };
const documentStates: Record<StockDocument["status"], [Tone, string]> = { pending: ["wait", t("Awaiting approval")], posted: ["good", t("Posted")], rejected: ["bad", t("Rejected")], reversed: ["plain", t("Reversed")] };
const transferStates: Record<Transfer["status"], [Tone, string]> = { in_transit: ["wait", t("In transit")], completed: ["good", t("Completed")], cancelled: ["bad", t("Cancelled")] };
const movementNames: Record<string, string> = {
  opening: t("Opening stock"), receipt: t("Received"), sale: t("Sold"), sale_return: t("Customer return"), supplier_return: t("Returned to supplier"),
  transfer_out: t("Transfer out"), transfer_in: t("Transfer in"), adjustment: t("Adjustment"), reversal: t("Reversal"),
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
    ["balances", t("On hand"), access.can("stock.view")], ["reorder", t("To buy again"), access.can("stock.view")], ["movements", t("Movement history"), access.can("stock.view")],
    ["entries", t("Entries & approvals"), access.can("stock.view") || access.can("stock.adjust.approve")], ["transfers", t("Transfers"), access.can("stock.view") || access.can("stock.transfer")],
  ];
  const visible = views.filter(([, , allowed]) => allowed);
  const current = visible.some(([id]) => id === view) ? view : visible[0]?.[0];

  return <section className="page-stack">
    <PageIntro title={t("Stock")} subtitle={t("Every change is a permanent movement. Mistakes are corrected with a reversal, never by editing.")} />
    <Loaded from={lookups}>{({ locations, products }) => {
      const usable = locations.filter((row) => row.isActive);
      const ready = usable.length > 0 && products.length > 0;
      const close = () => setAction(null);
      const saved = (next: View) => (text: string) => { setAction(null); setView(next); changed(text); };
      return <>
        {ready ? <div className="action-bar" role="group" aria-label={t("Stock actions")}>{actions.filter((item) => access.can(item.needs)).map((item) => <button key={item.id} className={item.id === "receipt" ? "button primary" : "button secondary"} aria-pressed={action === item.id} onClick={() => setAction(action === item.id ? null : item.id)}>{item.label}</button>)}</div>
          : <p className="inline-note">{products.length ? t("Add a warehouse or shop floor under Warehouses & locations before recording stock.") : t("Add a product under Products, and a location under Warehouses & locations, before recording stock.")}</p>}
        {action && action !== "count" && action !== "transfer" && <DocumentForm key={action} docType={action} locations={usable} products={products} inCharge={access.me.inCharge} currency={access.me.currency} onClose={close} onSaved={saved("entries")} />}
        {action === "count" && <CountForm locations={usable} products={products} inCharge={access.me.inCharge} onClose={close} onSaved={saved("entries")} />}
        {action === "transfer" && <TransferForm locations={usable} products={products} onClose={close} onSaved={saved("transfers")} />}
        {current && <div className="panel">
          <div className="segmented" role="tablist" aria-label={t("Stock views")}>{visible.map(([id, label]) => <button key={id} role="tab" aria-selected={id === current} className={id === current ? "selected" : ""} onClick={() => setView(id)}>{label}</button>)}</div>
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
  return <select className="search-input" aria-label={t("Location filter")} value={value} onChange={(event) => onChange(event.target.value)}><option value="">{t("All locations")}</option>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select>;
}

function Balances({ locations }: { locations: Location[] }) {
  const [locationId, setLocationId] = useState("");
  const [search, setSearch] = useState("");
  const [byProduct, setByProduct] = useState(false);
  const balances = useLoad(() => listBalances({ locationId, search, byProduct }), [locationId, search, byProduct]);
  return <>
    <div className="filter-row"><input className="search-input" aria-label={t("Search stock")} placeholder={t("Search name or SKU…")} value={search} onChange={(event) => setSearch(event.target.value)} /><LocationFilter locations={locations} value={locationId} onChange={setLocationId} /><label className="check-row"><input type="checkbox" checked={byProduct} onChange={(event) => setByProduct(event.target.checked)} />{" "}{t("Total per product")}</label></div>
    <Loaded from={balances}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Product")}</th>{!byProduct && <th>{t("Location")}</th>}<th className="number">{t("On hand")}</th></tr></thead><tbody>{page.items.map((row) => <tr key={`${row.productId}-${row.locationId ?? "all"}`}>
      <td><strong>{row.productName}</strong><small>{row.sku}{row.productActive ? "" : t(" · inactive")}</small></td>{!byProduct && <td>{row.locationName}<small>{row.branchName}</small></td>}<td className="number"><strong>{row.onHand} {row.unit}</strong>{row.equivalent && <small>{row.equivalent}</small>}</td>
    </tr>)}</tbody></table></div>{page.hasMore && <p className="inline-note table-note">{t("Showing the first {0}. Search or choose a location to narrow the list.", page.items.length)}</p>}</>
      : <Empty title={t("No stock to show")} text={search || locationId ? t("Nothing matches these filters.") : t("Record opening stock or a receipt to see balances here.")} />}</Loaded>
  </>;
}

/** Products at or below the level set on each product. */
function Reorder({ go, canBuy }: { go: ScreenProps["go"]; canBuy: boolean }) {
  const low = useLoad(lowStock, []);
  return <Loaded from={low}>{(rows) => rows.length ? <>
    <div className="filter-row no-print"><p className="empty-inline">{t("All your locations together, emptiest first.")}</p><PrintButton title={t("To buy again")} />{canBuy && <button className="button primary" onClick={() => go({ page: "purchasing", tab: "orders", id: "new" })}>{t("New purchase order")}</button>}</div>
    <div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("On hand")}</th><th className="number">{t("Buy again at")}</th><th className="number">{t("Already ordered")}</th></tr></thead><tbody>{rows.map((row) => <tr key={row.productId}><td><button className="table-action name" onClick={() => go({ page: "sales", tab: "products", id: row.productId })}>{row.productName}</button><small>{row.sku}</small></td><td className="number"><strong>{row.onHand} {row.unit}</strong></td><td className="number">{row.reorderLevel}</td><td className="number">{row.onOrder === "0" ? "—" : row.onOrder}</td></tr>)}</tbody></table></div></>
    : <Empty title={t("Nothing to buy again")} text={t("Open a product and fill in “Buy again when stock falls to”. It is listed here when stock reaches that level.")} />}</Loaded>;
}

const PAGE = 50;

function Movements({ locations, products }: { locations: Location[]; products: ProductOption[] }) {
  const [filter, setFilter] = useState({ locationId: "", productId: "", offset: 0 });
  const movements = useLoad(() => listMovements({ ...filter, limit: PAGE }), [filter]);
  return <>
    <div className="filter-row"><LocationFilter locations={locations} value={filter.locationId} onChange={(locationId) => setFilter({ ...filter, locationId, offset: 0 })} /><select className="search-input" aria-label={t("Product filter")} value={filter.productId} onChange={(event) => setFilter({ ...filter, productId: event.target.value, offset: 0 })}><option value="">{t("All products")}</option>{products.map((row) => <option key={row.id} value={row.id}>{row.sku} · {row.name}</option>)}</select></div>
    <Loaded from={movements}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("When")}</th><th>{t("Movement")}</th><th>{t("Product")}</th><th>{t("Location")}</th><th className="number">{t("Change")}</th><th>{t("Source")}</th><th>{t("By")}</th></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
      <td>{row.localTime}</td><td><strong>{movementNames[row.movementType] ?? row.movementType}</strong>{row.isReversed && <small>{t("Later reversed")}</small>}</td><td>{row.productName}<small>{row.sku}</small></td><td>{row.locationName}</td>
      <td className={`number ${row.quantity.startsWith("-") ? "change-out" : "change-in"}`}><strong>{row.quantity.startsWith("-") ? row.quantity.replace("-", "−") : `+${row.quantity}`} {row.unit}</strong></td><td>{row.sourceNumber}</td><td>{row.actorName}</td>
    </tr>)}</tbody></table></div><Pager offset={filter.offset} size={PAGE} hasMore={page.hasMore} onMove={(offset) => setFilter({ ...filter, offset })} /></> : <Empty title={t("No movements")} text={t("Posted stock changes appear here.")} />}</Loaded>
  </>;
}

function Entries({ locations, access, changed }: { locations: Location[]; access: Access; changed: (text: string) => void }) {
  const [filter, setFilter] = useState({ status: "", locationId: "" });
  const [openId, setOpenId] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const documents = useLoad(() => listStockDocuments(filter), [filter]);
  return <>
    <div className="filter-row"><LocationFilter locations={locations} value={filter.locationId} onChange={(locationId) => setFilter({ ...filter, locationId })} /><select className="search-input" aria-label={t("Status filter")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="">{t("Any status")}</option><option value="pending">{t("Awaiting approval")}</option><option value="posted">{t("Posted")}</option><option value="rejected">{t("Rejected")}</option><option value="reversed">{t("Reversed")}</option></select></div>
    <Loaded from={documents}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>{t("Entry")}</th><th>{t("Location")}</th><th>{t("Date")}</th><th>{t("Recorded by")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{rows.map((row) => {
      const [tone, label] = documentStates[row.status];
      return <Fragment key={row.id}><tr>
        <td><strong>{row.number}</strong><small>{documentNames[row.docType]} · {row.lineCount} {row.lineCount === 1 ? t("line") : t("lines")}</small></td><td>{row.locationName}</td><td>{longDate(row.businessDate)}</td><td>{row.createdByName}</td><td><Pill tone={tone}>{label}</Pill></td>
        <td className="row-actions"><button className="table-action" aria-expanded={openId === row.id} aria-label={`${openId === row.id ? t("Close") : t("Details")} ${row.number}`} onClick={() => setOpenId(openId === row.id ? null : row.id)}>{openId === row.id ? t("Close") : t("Details")}</button>
          {row.canApprove && <button className="table-action" onClick={() => setAsk({ title: t("Approve {0}?", row.number), text: t("The change posts to stock now."), confirm: t("Approve and post"), reason: "optional", run: async (note) => { await approveStockDocument(row.id, note || null); changed(t("{0} approved and posted.", row.number)); } })}>{t("Approve")}</button>}
          {row.canReject && <button className="table-action" onClick={() => setAsk({ title: t("Reject {0}?", row.number), text: t("Stock does not change. The request stays in history."), confirm: t("Reject"), reason: "required", run: async (note) => { await rejectStockDocument(row.id, note); changed(t("{0} rejected.", row.number)); } })}>{t("Reject")}</button>}
          {row.canReverse && <button className="table-action" onClick={() => setAsk({ title: t("Reverse {0}?", row.number), text: t("Posts the opposite movements. The original entry and the reversal both stay in history. Record a new entry afterwards if a corrected one is needed."), confirm: t("Reverse entry"), reason: "required", run: async (reason) => { await reverseStockDocument(row.id, reason); changed(t("{0} reversed.", row.number)); } })}>{t("Reverse")}</button>}</td>
      </tr>{openId === row.id && <tr className="detail-row"><td colSpan={6}><DocumentDetails id={row.id} currency={access.me.currency} /></td></tr>}</Fragment>;
    })}</tbody></table></div> : <Empty title={t("No entries")} text={t("Opening stock, receipts, adjustments and counts appear here.")} />}</Loaded>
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
        {row.supplierName && <div><dt>{t("Supplier")}</dt><dd>{row.supplierName}</dd></div>}{row.reference && <div><dt>{t("Reference")}</dt><dd>{row.reference}</dd></div>}{row.reason && <div><dt>{t("Reason")}</dt><dd>{row.reason}</dd></div>}
        {row.decidedByName && <div><dt>{row.status === "rejected" ? t("Rejected by") : t("Approved by")}</dt><dd>{row.decidedByName}{row.decisionNote ? ` · ${row.decisionNote}` : ""}</dd></div>}
        {row.reversedByName && <div><dt>{t("Reversed by")}</dt><dd>{row.reversedByName} · {row.reversalReason}</dd></div>}
      </dl>
      <table><thead><tr><th>{t("Product")}</th><th className="number">{count ? t("Counted") : t("Entered")}</th>{count && <th className="number">{t("Expected")}</th>}<th className="number">{count ? t("Difference") : t("Stock change")}</th>{cost && <th className="number">{t("Unit cost")}</th>}</tr></thead><tbody>{row.lines.map((line, index) => <tr key={index}>
        <td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.enteredQuantity} {line.unitName}</td>{count && <td className="number">{line.expected} {line.baseUnit}</td>}<td className="number">{line.quantity} {line.baseUnit}</td>{cost && <td className="number">{line.unitCost ? `${currency} ${line.unitCost}` : "—"}</td>}
      </tr>)}</tbody></table>
    </div>;
  }}</Loaded>;
}

function Transfers({ changed }: { changed: (text: string) => void }) {
  const transfers = useLoad(listTransfers, []);
  const [open, setOpen] = useState<{ id: string; receiving: boolean } | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  return <><Loaded from={transfers}>{(rows) => rows.length ? <div className="table-wrap"><table><thead><tr><th>{t("Transfer")}</th><th>{t("From → to")}</th><th>{t("Date")}</th><th>{t("Dispatched by")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{rows.map((row) => {
    const [tone, label] = transferStates[row.status];
    const shown = open?.id === row.id ? open : null;
    return <Fragment key={row.id}><tr>
      <td><strong>{row.number}</strong><small>{row.lines.length} {row.lines.length === 1 ? t("line") : t("lines")}</small></td><td>{row.fromLocationName} → {row.toLocationName}</td><td>{longDate(row.businessDate)}</td><td>{row.createdByName}</td><td><Pill tone={tone}>{label}</Pill>{row.hasDiscrepancy && <small>{t("With discrepancy")}</small>}</td>
      <td className="row-actions"><button className="table-action" aria-expanded={!!shown && !shown.receiving} onClick={() => setOpen(shown && !shown.receiving ? null : { id: row.id, receiving: false })}>{shown && !shown.receiving ? t("Close") : t("Details")}</button>
        {row.canReceive && <button className="table-action" onClick={() => setOpen({ id: row.id, receiving: true })}>{t("Receive")}</button>}
        {row.canCancel && <button className="table-action" onClick={() => setAsk({ title: t("Cancel {0}?", row.number), text: t("The stock returns to {0}.", row.fromLocationName), confirm: t("Cancel transfer"), reason: "required", run: async (reason) => { await cancelTransfer(row.id, reason); changed(t("{0} cancelled.", row.number)); } })}>{t("Cancel")}</button>}</td>
    </tr>{shown && <tr className="detail-row"><td colSpan={6}>{shown.receiving ? <ReceiveTransferForm transfer={row} onClose={() => setOpen(null)} onSaved={changed} /> : <TransferDetails transfer={row} />}</td></tr>}</Fragment>;
  })}</tbody></table></div> : <Empty title={t("No transfers")} text={t("Stock moved between locations appears here until and after it arrives.")} />}</Loaded>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</>;
}

function TransferDetails({ transfer }: { transfer: Transfer }) {
  return <div className="record">
    {(transfer.reason || transfer.reference || transfer.cancelReason) && <dl className="detail-list">{transfer.reference && <div><dt>{t("Reference")}</dt><dd>{transfer.reference}</dd></div>}{transfer.reason && <div><dt>{t("Reason")}</dt><dd>{transfer.reason}</dd></div>}{transfer.cancelReason && <div><dt>{t("Cancelled because")}</dt><dd>{transfer.cancelReason}</dd></div>}</dl>}
    <table><thead><tr><th>{t("Product")}</th><th className="number">{t("Dispatched")}</th><th className="number">{t("Received")}</th><th className="number">{t("Damaged")}</th><th className="number">{t("Short")}</th><th className="number">{t("In transit")}</th></tr></thead><tbody>{transfer.lines.map((line) => <tr key={line.id}>
      <td><strong>{line.productName}</strong><small>{line.discrepancyReasons.length ? line.discrepancyReasons.join("; ") : line.sku}</small></td><td className="number">{line.quantity} {line.baseUnit}<small>{line.enteredQuantity} {line.unitName}</small></td><td className="number">{line.received}</td><td className="number">{line.damaged}</td><td className="number">{line.short}</td><td className="number">{transfer.status === "cancelled" ? "0" : line.outstanding}</td>
    </tr>)}</tbody></table>
  </div>;
}
