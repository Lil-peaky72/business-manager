import { useState, type FormEvent } from "react";
import { Empty, Field, FormError, FormPanel, Loaded, textOf, optionalOf, useLoad, useSubmit } from "../ui";
import { createStockDocument, dispatchTransfer, newRequestId, receiveTransfer, stockPosition, type DocumentType, type LineInput, type Location, type ProductOption, type ProductUnit, type Transfer } from "./api";
import { ProductPicker } from "./ProductPicker";
import { t, word } from "../i18n";

type Line = { key: number; product: ProductOption | null; unitId: string; quantity: string; cost: string; direction: "increase" | "decrease" };
const blank = (key: number): Line => ({ key, product: null, unitId: "", quantity: "", cost: "", direction: "decrease" });

function useLines() {
  const [lines, setLines] = useState<Line[]>([blank(0)]);
  const change = (key: number, patch: Partial<Line>) => setLines((old) => old.map((line) => (line.key === key ? { ...line, ...patch } : line)));
  const add = () => setLines((old) => [...old, blank(Math.max(-1, ...old.map((line) => line.key)) + 1)]);
  const remove = (key: number) => setLines((old) => old.filter((line) => line.key !== key));
  const problem = () => {
    const unfinished = lines.findIndex((line) => !line.product || !line.unitId || !line.quantity.trim());
    return unfinished < 0 ? null : t("Line {0}: choose a product from the list, a unit and a quantity.", unfinished + 1);
  };
  return { lines, change, add, remove, problem };
}

function LineEditor({ editor, products, unitsOf, cost, direction }: { editor: ReturnType<typeof useLines>; products: ProductOption[]; unitsOf: (product: ProductOption) => ProductUnit[]; cost?: string | undefined; direction?: boolean }) {
  const { lines, change, add, remove } = editor;
  return <div className="line-editor">{lines.map((line, index) => {
    const units = line.product ? unitsOf(line.product) : [];
    return <fieldset key={line.key} className="line-row"><legend>{t("Line {0}", index + 1)}</legend>
      <Field label={t("Product")}><ProductPicker label={t("Product, line {0}", index + 1)} options={products} value={line.product} onChange={(product) => change(line.key, { product, unitId: product ? unitsOf(product)[0]?.id ?? "" : "" })} /></Field>
      {direction && <Field label={t("Change")}><select aria-label={t("Change, line {0}", index + 1)} value={line.direction} onChange={(event) => change(line.key, { direction: event.target.value === "increase" ? "increase" : "decrease" })}><option value="decrease">{t("Decrease")}</option><option value="increase">{t("Increase")}</option></select></Field>}
      <Field label={t("Quantity")}><input aria-label={t("Quantity, line {0}", index + 1)} inputMode="decimal" value={line.quantity} onChange={(event) => change(line.key, { quantity: event.target.value })} /></Field>
      <Field label={t("Unit")}><select aria-label={t("Unit, line {0}", index + 1)} value={line.unitId} disabled={!units.length} onChange={(event) => change(line.key, { unitId: event.target.value })}>{units.length ? units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}{unit.isBase ? "" : ` (${unit.factorDen === 1 ? unit.factorNum : `${unit.factorNum}/${unit.factorDen}`} ${line.product?.baseUnitSymbol ?? ""})`}</option>) : <option value="">—</option>}</select></Field>
      {cost && <Field label={t("Unit cost ({0}, optional)", cost)}><input aria-label={t("Unit cost, line {0}", index + 1)} inputMode="decimal" value={line.cost} onChange={(event) => change(line.key, { cost: event.target.value })} /></Field>}
      <button type="button" className="icon-button" aria-label={t("Remove line {0}", index + 1)} disabled={lines.length === 1} onClick={() => remove(line.key)}>×</button>
    </fieldset>;
  })}<button type="button" className="text-button" onClick={add}>{t("＋ Add another line")}</button></div>;
}

function LocationSelect({ name, locations, defaultValue }: { name: string; locations: Location[]; defaultValue?: string | undefined }) {
  return <select name={name} required defaultValue={defaultValue ?? locations[0]?.id}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select>;
}
/** The owner may approve their own request; everyone else needs a second person. */
function PostNow({ inCharge }: { inCharge: boolean }) {
  return inCharge ? <label className="check-row"><input type="checkbox" name="postNow" />{" "}{t("Approve and post now")}</label> : <p className="inline-note">{t("Someone else with approval permission must approve this before stock changes.")}</p>;
}

const forms = {
  opening: { title: t("Opening stock"), text: t("The quantity you start with. Allowed once per product and location."), button: t("Post opening stock"), units: (product: ProductOption) => product.units },
  receipt: { title: t("Receive stock"), text: t("Goods arriving from outside the business."), button: t("Post receipt"), units: (product: ProductOption) => product.units.filter((unit) => unit.forPurchase) },
  adjustment: { title: t("Adjust stock"), text: t("Damage, loss, expiry or found stock."), button: t("Submit adjustment"), units: (product: ProductOption) => product.units },
} as const;

export function DocumentForm({ docType, locations, products, inCharge, currency, onClose, onSaved }: { docType: Exclude<DocumentType, "count">; locations: Location[]; products: ProductOption[]; inCharge: boolean; currency: string; onClose: () => void; onSaved: (text: string) => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const editor = useLines();
  const form = forms[docType];
  const adjustment = docType === "adjustment";
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => {
      const problem = editor.problem();
      if (problem) throw problem;
      const lines: LineInput[] = editor.lines.map((line) => ({ productUnitId: line.unitId, quantity: line.quantity.trim(), unitCost: adjustment ? null : line.cost.trim() || null, direction: adjustment ? line.direction : null }));
      const document = await createStockDocument(requestId, {
        docType, locationId: textOf(data, "locationId"), supplierName: optionalOf(data, "supplierName"), reference: optionalOf(data, "reference"),
        reason: optionalOf(data, "reason"), lines, postNow: data.has("postNow"), countedAsOf: null,
      });
      onSaved(document.status === "pending" ? t("{0} submitted for approval.", document.number) : t("{0} posted.", document.number));
    });
  }
  return <FormPanel title={form.title} text={form.text} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={t("Location")}><LocationSelect name="locationId" locations={locations} /></Field>
    {docType === "receipt" && <Field label={t("Supplier (optional)")} error={errorFor("supplierName")}><input name="supplierName" maxLength={160} /></Field>}
    {!adjustment && <Field label={docType === "receipt" ? t("Delivery note or invoice (optional)") : t("Source, such as a stock sheet (optional)")} error={errorFor("reference")}><input name="reference" maxLength={80} /></Field>}
    {adjustment && <Field label={t("Reason")} error={errorFor("reason")}><input name="reason" required maxLength={240} /></Field>}
    <LineEditor editor={editor} products={adjustment ? products : products.filter((product) => product.isActive)} unitsOf={form.units} cost={adjustment ? undefined : currency} direction={adjustment} />
    {!adjustment && <p className="inline-note">{t("Unit cost is kept for later costing. No valuation or margin is calculated from it yet.")}</p>}
    {adjustment && <PostNow inCharge={inCharge} />}
    <FormError failure={failure} shown={["supplierName", "reference", "reason"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Posting…") : form.button}</button></div>
  </form></FormPanel>;
}

export function CountForm({ locations, products, inCharge, onClose, onSaved }: { locations: Location[]; products: ProductOption[]; inCharge: boolean; onClose: () => void; onSaved: (text: string) => void }) {
  const [locationId, setLocationId] = useState(locations[0]?.id ?? "");
  return <FormPanel title={t("Count stock")} text={t("Fill in only what you counted. Differences are worked out from the moment this sheet was opened.")} onClose={onClose}>
    <div className="picker-row"><Field label={t("Location")}><select value={locationId} onChange={(event) => setLocationId(event.target.value)}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select></Field></div>
    <CountSheet key={locationId} locationId={locationId} products={products} inCharge={inCharge} onClose={onClose} onSaved={onSaved} />
  </FormPanel>;
}

function CountSheet({ locationId, products, inCharge, onClose, onSaved }: { locationId: string; products: ProductOption[]; inCharge: boolean; onClose: () => void; onSaved: (text: string) => void }) {
  const position = useLoad(() => stockPosition(locationId), [locationId]);
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const [counted, setCounted] = useState<Record<string, string>>({});
  const [search, setSearch] = useState("");
  return <Loaded from={position}>{(sheet) => {
    const expected = new Map(sheet.items.map((item) => [item.productId, item.onHand]));
    const query = search.trim().toLowerCase();
    const rows = products.filter((product) => (product.isActive || expected.has(product.id)) && (!query || `${product.sku} ${product.name}`.toLowerCase().includes(query)))
      .sort((a, b) => Number(expected.has(b.id)) - Number(expected.has(a.id)));
    const filled = Object.entries(counted).filter(([, quantity]) => quantity.trim());
    function save(event: FormEvent<HTMLFormElement>) {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      void submit(async () => {
        if (!filled.length) throw t("Enter at least one counted quantity.");
        const lines = filled.map(([productId, quantity]): LineInput => {
          const base = products.find((product) => product.id === productId)?.units.find((unit) => unit.isBase);
          return { productUnitId: base?.id ?? "", quantity: quantity.trim(), unitCost: null, direction: null };
        });
        const document = await createStockDocument(requestId, { docType: "count", locationId, supplierName: null, reference: null, reason: optionalOf(data, "reason"), lines, postNow: data.has("postNow"), countedAsOf: sheet.asOf });
        onSaved(document.status === "pending" ? t("{0} submitted for approval.", document.number) : t("{0} posted.", document.number));
      });
    }
    return <form className="form-stack" onSubmit={save}>
      <input className="search-input" type="search" aria-label={t("Search count sheet")} placeholder={t("Search name or SKU…")} value={search} onChange={(event) => setSearch(event.target.value)} />
      {rows.length ? <div className="count-sheet"><table><thead><tr><th>{t("Product")}</th><th className="number">{t("In the system")}</th><th>{t("Counted")}</th></tr></thead><tbody>{rows.map((product) => <tr key={product.id}>
        <td><strong>{product.name}</strong><small>{product.sku}</small></td><td className="number">{expected.get(product.id) ?? "0"} {product.baseUnitSymbol}</td><td><span className="with-unit"><input aria-label={t("Counted {0}", product.name)} inputMode="decimal" value={counted[product.id] ?? ""} onChange={(event) => setCounted({ ...counted, [product.id]: event.target.value })} /> {product.baseUnitSymbol}</span></td>
      </tr>)}</tbody></table></div> : <Empty title={t("No matching products")} text={t("Try another search.")} />}
      <Field label={t("Note (optional)")} error={errorFor("reason")}><input name="reason" maxLength={240} /></Field>
      <PostNow inCharge={inCharge} />
      <FormError failure={failure} shown={["reason"]} />
      <div className="form-actions"><span className="empty-inline">{t("{0} counted", filled.length)}</span><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Submitting…") : t("Submit count")}</button></div>
    </form>;
  }}</Loaded>;
}

export function TransferForm({ locations, products, onClose, onSaved }: { locations: Location[]; products: ProductOption[]; onClose: () => void; onSaved: (text: string) => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const editor = useLines();
  if (locations.length < 2) return <FormPanel title={t("Transfer stock")} text={t("Move stock between two locations.")} onClose={onClose}><Empty title={t("Add another location")} text={t("A transfer needs two active locations.")} /></FormPanel>;
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => {
      const problem = editor.problem();
      if (problem) throw problem;
      const transfer = await dispatchTransfer(requestId, {
        fromLocationId: textOf(data, "from"), toLocationId: textOf(data, "to"), reason: optionalOf(data, "reason"), reference: optionalOf(data, "reference"),
        lines: editor.lines.map((line) => ({ productUnitId: line.unitId, quantity: line.quantity.trim() })), receiveNow: data.has("receiveNow"),
      });
      onSaved(transfer.status === "completed" ? t("{0} moved.", transfer.number) : t("{0} dispatched. Receive it when it arrives.", transfer.number));
    });
  }
  return <FormPanel title={t("Transfer stock")} text={t("Stock leaves the first location now and reaches the second when it is received.")} onClose={onClose}><form className="employee-form" onSubmit={save}>
    <Field label={word("From")}><LocationSelect name="from" locations={locations} /></Field>
    <Field label={word("To")} error={errorFor("toLocationId")}><LocationSelect name="to" locations={locations} defaultValue={locations[1]?.id} /></Field>
    <Field label={t("Reason (optional)")} error={errorFor("reason")}><input name="reason" maxLength={240} /></Field>
    <Field label={t("Reference (optional)")} error={errorFor("reference")}><input name="reference" maxLength={80} /></Field>
    <LineEditor editor={editor} products={products} unitsOf={(product) => product.units} />
    <label className="check-row"><input type="checkbox" name="receiveNow" />{" "}{t("It has already arrived in full")}</label>
    <FormError failure={failure} shown={["toLocationId", "reason", "reference"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Posting…") : t("Dispatch transfer")}</button></div>
  </form></FormPanel>;
}

export function ReceiveTransferForm({ transfer, onClose, onSaved }: { transfer: Transfer; onClose: () => void; onSaved: (text: string) => void }) {
  const { busy, failure, submit } = useSubmit();
  const [requestId] = useState(newRequestId);
  const open = transfer.lines.filter((line) => line.outstanding !== "0");
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    void submit(async () => {
      const after = await receiveTransfer(requestId, {
        transferId: transfer.id, note: optionalOf(data, "note"),
        lines: open.map((line) => ({ transferLineId: line.id, received: optionalOf(data, `received-${line.id}`), damaged: optionalOf(data, `damaged-${line.id}`), short: optionalOf(data, `short-${line.id}`), reason: optionalOf(data, `reason-${line.id}`), inBaseUnits: true })),
      });
      onSaved(after.status === "completed" ? t("{0} completed.", after.number) : t("{0}: part received, the rest is still in transit.", after.number));
    });
  }
  return <form className="form-stack record" aria-label={t("Receive {0}", transfer.number)} onSubmit={save}>
    <p className="empty-inline">{t("Leave out anything still on its way. Damaged and short quantities do not become stock and need a reason.")}</p>
    <table><thead><tr><th>{t("Product")}</th><th className="number">{t("In transit")}</th><th>{t("Received")}</th><th>{t("Damaged")}</th><th>{t("Short")}</th><th>{t("Reason")}</th></tr></thead><tbody>{open.map((line) => <tr key={line.id}>
      <td><strong>{line.productName}</strong><small>{line.sku}</small></td><td className="number">{line.outstanding} {line.baseUnit}{line.outstandingInUnit && <small>{line.outstandingInUnit} {line.unitName}</small>}</td>
      <td><input className="short-input" name={`received-${line.id}`} aria-label={t("Received {0}", line.productName)} inputMode="decimal" defaultValue={line.outstanding} /></td><td><input className="short-input" name={`damaged-${line.id}`} aria-label={t("Damaged {0}", line.productName)} inputMode="decimal" /></td><td><input className="short-input" name={`short-${line.id}`} aria-label={t("Short {0}", line.productName)} inputMode="decimal" /></td><td><input name={`reason-${line.id}`} aria-label={t("Reason {0}", line.productName)} maxLength={240} /></td>
    </tr>)}</tbody></table>
    <Field label={t("Note (optional)")}><input name="note" maxLength={240} /></Field>
    <FormError failure={failure} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Close")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Record arrival")}</button></div>
  </form>;
}
