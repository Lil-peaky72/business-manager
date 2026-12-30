import { useEffect, useRef, useState } from "react";
import { ScanBarcode } from "lucide-react";
import type { ScreenProps } from "../access";
import { Empty, Field, FormError, Loaded, PageIntro, messageOf, useLoad, useSubmit } from "../ui";
import { listLocations, newRequestId, productOptions, type Location, type ProductOption } from "../operations/api";
import { ProductPicker } from "../operations/ProductPicker";
import { getCustomer, postSale, quoteSale, saveSaleDraft, type Customer, type Quote, type Sale, type SaleInput } from "./api";
import { PaymentChoice, fullCash, paymentOf } from "./PaymentChoice";
import { CustomerPicker, isRepeated } from "./shared";
import { t } from "../i18n";

type Line = { key: number; product: ProductOption | null; unitId: string; quantity: string; price: string; discount: string };
const blank = (key: number): Line => ({ key, product: null, unitId: "", quantity: "", price: "", discount: "" });
const selling = (product: ProductOption) => product.units.filter((unit) => unit.forSale);

export function NewSale({ draft, onSaved, ...props }: ScreenProps & { draft?: Sale | undefined; onSaved: (sale: Sale, text: string) => void }) {
  const lookups = useLoad(async () => {
    const [locations, products, customer] = await Promise.all([listLocations(), productOptions(), draft?.customerId ? getCustomer(draft.customerId) : null]);
    return { locations: locations.filter((row) => row.isActive), products: products.filter((row) => row.isActive), customer };
  }, [draft?.id]);
  return <section className="page-stack">
    <PageIntro title={draft ? t("Edit draft sale") : t("New sale")} subtitle={t("Prices come from your price list, and stock leaves the location when the sale is completed.")} />
    <Loaded from={lookups}>{({ locations, products, customer }) => locations.length && products.length
      ? <Cart {...props} draft={draft} startCustomer={customer} locations={locations} products={products} onSaved={onSaved} />
      : <div className="panel"><Empty title={t("Not ready to sell yet")} text={products.length ? t("Add a warehouse or shop floor under Inventory first.") : t("Add a product with a price first.")} /></div>}</Loaded>
  </section>;
}

function linesOf(draft: Sale | undefined, products: ProductOption[]): Line[] {
  if (!draft) return [blank(0)];
  return draft.lines.map((line, key) => ({
    key, product: products.find((product) => product.id === line.productId) ?? null, unitId: line.productUnitId, quantity: line.quantity,
    price: line.isOverride ? line.unitPrice : "", discount: line.discount === "0" ? "" : line.discount,
  }));
}

function Cart({ access, draft, startCustomer, locations, products, onSaved }: ScreenProps & { draft?: Sale | undefined; startCustomer: Customer | null; locations: Location[]; products: ProductOption[]; onSaved: (sale: Sale, text: string) => void }) {
  const [locationId, setLocationId] = useState(draft?.locationId ?? locations[0]?.id ?? "");
  const [customer, setCustomer] = useState<Customer | null>(startCustomer);
  const [note, setNote] = useState(draft?.note ?? "");
  const [lines, setLines] = useState(() => linesOf(draft, products));
  const [choice, setChoice] = useState(fullCash);
  const [requestIds] = useState(() => ({ post: newRequestId(), save: newRequestId() }));
  const { busy, failure, submit, errorFor } = useSubmit();
  const branch = locations.find((row) => row.id === locationId)?.branchName ?? "";
  const canReceive = access.can("payment.receive");
  const canOverride = access.can("sale.discount.override");

  const filled = lines.filter((line) => line.product && line.unitId && line.quantity.trim());
  const unfinished = lines.some((line) => !(line.product && line.unitId && line.quantity.trim()) && (line.product || line.quantity.trim()));
  const input: SaleInput = {
    locationId, customerId: customer?.id ?? null, note: note.trim() || null,
    lines: filled.map((line) => ({ productUnitId: line.unitId, quantity: line.quantity.trim(), unitPrice: line.price.trim() || null, discount: line.discount.trim() || null })),
  };
  const quote = useQuote(input, draft?.id ?? null);
  const ready = quote.quote !== null && !quote.loading && !unfinished && filled.length > 0;
  const enough = quote.quote?.lines.every((line) => line.enoughStock) ?? true;

  const change = (key: number, patch: Partial<Line>) => setLines((old) => old.map((line) => (line.key === key ? { ...line, ...patch } : line)));
  const add = () => setLines((old) => [...old, blank(Math.max(-1, ...old.map((line) => line.key)) + 1)]);
  /** Counts one more of the scanned pack, on its own line or on a new one. */
  function scan(product: ProductOption, unitId: string) {
    setLines((old) => {
      const same = old.find((line) => line.unitId === unitId && /^\d*$/.test(line.quantity.trim()));
      if (same) return old.map((line) => (line === same ? { ...line, quantity: String(BigInt(line.quantity.trim() || "0") + 1n) } : line));
      const fresh = { ...blank(Math.max(-1, ...old.map((line) => line.key)) + 1), product, unitId, quantity: "1" };
      return [...old.filter((line) => line.product || line.quantity.trim()), fresh];
    });
  }
  function chooseCustomer(next: Customer | null) {
    setCustomer(next);
    setChoice((old) => ({ ...old, useCredit: "", mode: next ? old.mode : "full" }));
  }

  const save = () => submit(async () => {
    const sale = await saveSaleDraft(requestIds.save, draft ? { id: draft.id, version: draft.version } : null, input);
    onSaved(sale, t("Draft saved. It does not hold any stock."));
  });
  const complete = () => submit(async () => {
    if (!quote.quote) return;
    const sale = await postSale(requestIds.post, { draft: null, sale: input, expectedTotal: quote.quote.total, ...paymentOf(choice, quote.quote.total) });
    onSaved(sale, t("{0} completed.", sale.number ?? t("Sale")));
  });

  return <div className="sale-layout">
    <div className="panel">
      <div className="employee-form sale-head">
        <Field label={t("Sell from")}><select value={locationId} onChange={(event) => setLocationId(event.target.value)}>{locations.map((row) => <option key={row.id} value={row.id}>{row.name} · {row.branchName}</option>)}</select></Field>
        {access.can("customer.view") && <Field label={t("Customer")}><CustomerPicker value={customer} onChange={chooseCustomer} /></Field>}
      </div>
      <ScanBox products={products} onFound={scan} />
      <div className="line-editor">{lines.map((line, index) => {
        const units = line.product ? selling(line.product) : [];
        const priced = quote.quote?.lines.find((row) => row.productUnitId === line.unitId);
        const label = (name: string) => t("{0}, line {1}", name, index + 1);
        return <fieldset key={line.key} className="line-row sale-line"><legend>{t("Line {0}", index + 1)}</legend>
          <Field label={t("Product")}><ProductPicker label={label(t("Product"))} options={products} value={line.product} onChange={(product) => change(line.key, { product, unitId: product ? selling(product)[0]?.id ?? "" : "", price: "", discount: "" })} /></Field>
          <Field label={t("Quantity")}><input aria-label={label(t("Quantity"))} inputMode="decimal" value={line.quantity} onChange={(event) => change(line.key, { quantity: event.target.value })} /></Field>
          <Field label={t("Unit")}><select aria-label={label(t("Unit"))} value={line.unitId} disabled={!units.length} onChange={(event) => change(line.key, { unitId: event.target.value, price: "", discount: "" })}>{units.length ? units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>) : <option value="">—</option>}</select></Field>
          <Field label={t("Price each")}><input aria-label={label(t("Price each"))} inputMode="decimal" value={line.price} disabled={!canOverride} placeholder={priced?.listPrice ?? t("Set price")} onChange={(event) => change(line.key, { price: event.target.value })} /></Field>
          {canOverride && <Field label={t("Discount")}><input aria-label={label(t("Discount"))} inputMode="decimal" value={line.discount} placeholder="0" onChange={(event) => change(line.key, { discount: event.target.value })} /></Field>}
          <div className="line-total"><span>{t("Total")}</span><strong>{priced?.total ?? "—"}</strong>{priced && <small className={priced.enoughStock ? "" : "field-error"}>{t("{0} {1} in stock", priced.available, priced.baseUnit)}</small>}</div>
          <button type="button" className="icon-button" aria-label={t("Remove line {0}", index + 1)} disabled={lines.length === 1} onClick={() => setLines((old) => old.filter((row) => row.key !== line.key))}>×</button>
        </fieldset>;
      })}<button type="button" className="text-button" onClick={add}>{t("＋ Add another product")}</button></div>
      {quote.error && <p className="form-error" role="alert">{quote.error}</p>}
      <Field label={t("Note (optional)")} error={errorFor("note")}><input value={note} maxLength={500} onChange={(event) => setNote(event.target.value)} /></Field>
    </div>
    <aside className="panel sale-summary" aria-label={t("Sale summary")}>
      <h3>{t("Summary")}</h3>
      <dl><div><dt>{t("Subtotal")}</dt><dd>{quote.quote?.subtotal ?? "0"}</dd></div>{quote.quote && quote.quote.discount !== "0" && <div><dt>{t("Discount")}</dt><dd>−{quote.quote.discount}</dd></div>}<div className="grand"><dt>{t("Total")}</dt><dd>{access.me.currency} {quote.quote?.total ?? "0"}</dd></div></dl>
      {!draft && access.can("sale.post") && <PaymentChoice value={choice} onChange={setChoice} total={quote.quote?.total ?? "0"} currency={access.me.currency} customer={customer} canReceive={canReceive} canUseCredit={access.can("payment.allocate")} errorFor={errorFor} askRepeated={isRepeated(failure)} />}
      {!enough && <p className="form-error">{t("Not enough stock at this location{0} to complete the sale.", branch ? t(" in {0}", branch) : "")}</p>}
      {unfinished && <p className="empty-inline">{t("Finish or remove the incomplete line.")}</p>}
      <FormError failure={failure} shown={["amount", "useCredit", "reference", "note"]} />
      <div className="sale-buttons">
        {!draft && access.can("sale.post") && <button type="button" className="button primary" disabled={busy || !ready || !enough || (!canReceive && choice.mode !== "credit")} onClick={() => void complete()}>{busy ? t("Working…") : t("Complete sale")}</button>}
        <button type="button" className="button secondary" disabled={busy || !ready} onClick={() => void save()}>{draft ? t("Save changes") : t("Save as draft")}</button>
      </div>
    </aside>
  </div>;
}

/** Takes what a barcode scanner types: the code, then Enter. */
function ScanBox({ products, onFound }: { products: ProductOption[]; onFound: (product: ProductOption, unitId: string) => void }) {
  const [code, setCode] = useState("");
  const [said, setSaid] = useState<{ good: boolean; text: string } | null>(null);
  function look() {
    const typed = code.trim().toLowerCase();
    if (!typed) return;
    setCode("");
    for (const product of products) {
      const unit = product.units.find((row) => row.barcode?.toLowerCase() === typed) ?? (product.sku.toLowerCase() === typed ? selling(product)[0] : undefined);
      if (!unit) continue;
      if (!unit.forSale) { setSaid({ good: false, text: t("{0} is not sold by the {1}.", product.name, unit.unitName) }); return; }
      onFound(product, unit.id);
      setSaid({ good: true, text: t("{0}, 1 {1} added.", product.name, unit.unitName) });
      return;
    }
    setSaid({ good: false, text: t("No product has the code {0}. Add it to the product first.", code.trim()) });
  }
  return <div className="scan-box"><ScanBarcode size={22} aria-hidden="true" /><input aria-label={t("Scan barcode")} placeholder={t("Scan a barcode, or type a code and press Enter")} value={code} autoFocus autoComplete="off" onChange={(event) => setCode(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter") { event.preventDefault(); look(); } }} />{said && <span className={said.good ? "good" : "bad"} role={said.good ? "status" : "alert"}>{said.text}</span>}</div>;
}

/** Asks the backend for prices shortly after typing stops, keeping only the latest answer. */
function useQuote(input: SaleInput, draftId: string | null) {
  const key = JSON.stringify({ locationId: input.locationId, lines: input.lines });
  const [state, setState] = useState<{ quote: Quote | null; error: string | null; loading: boolean }>({ quote: null, error: null, loading: false });
  const latest = useRef(input);
  latest.current = input;
  useEffect(() => {
    if (!latest.current.lines.length || !latest.current.locationId) { setState({ quote: null, error: null, loading: false }); return; }
    let current = true;
    setState((old) => ({ ...old, loading: true }));
    const timer = setTimeout(() => {
      quoteSale({ ...latest.current, customerId: null, note: null }, draftId).then(
        (quote) => { if (current) setState({ quote, error: null, loading: false }); },
        (error: unknown) => { if (current) setState({ quote: null, error: messageOf(error), loading: false }); },
      );
    }, 200);
    return () => { current = false; clearTimeout(timer); };
  }, [key, draftId]);
  return state;
}
