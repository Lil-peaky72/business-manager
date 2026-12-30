import { useState, type FormEvent, type KeyboardEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, textOf, optionalOf, useLoad, useSubmit, type Ask } from "../ui";
import {
  addProductUnit, createProduct, getProduct, listBalances, listCategories, listPrices, listProducts, listUnits, retireProductUnit,
  setProductActive, setProductBarcode, setProductUnitUse, updateProduct, type Category, type ProductDetail, type ProductUnit, type Unit,
} from "./api";
import { ImportPanel } from "../importing/ImportPanel";
import type { Access, ScreenProps } from "../access";
import { PriceTable } from "./PricesScreen";

const NO_FILTER = { search: "", categoryId: "", status: "active" };

export function ProductsScreen({ access, notify, go, id, adding: startAdding = false }: ScreenProps & { id?: string | undefined; adding?: boolean }) {
  const [filter, setFilter] = useState(NO_FILTER);
  const [openId, setOpenId] = useState<string | null>(id ?? null);
  const [adding, setAdding] = useState(startAdding);
  const [importing, setImporting] = useState(false);
  const products = useLoad(() => listProducts(filter), [filter]);
  const lookups = useLoad(async () => { const [categories, units] = await Promise.all([listCategories(), listUnits()]); return { categories, units }; }, []);

  if (openId) return <ProductDetails id={openId} access={access} notify={notify} go={go} categories={lookups.data?.categories ?? []} units={lookups.data?.units ?? []} onBack={() => { setOpenId(null); void products.reload(); }} />;

  return <section className="page-stack">
    <PageIntro title="Products" subtitle="The catalogue shared by every branch." action={access.canEverywhere("product.create") && <div className="toolbar-actions"><button className="button secondary" onClick={() => { setAdding(false); setImporting(true); }}>Import from Excel</button><button className="button primary" onClick={() => { setImporting(false); setAdding(true); }}>＋ Add product</button></div>} />
    {importing && <ImportPanel kind="products" onClose={() => setImporting(false)} onDone={(text) => { setImporting(false); notify(text); void products.reload(); void lookups.reload(); }} />}
    {adding && <FormPanel title="New product" text="Saved to the encrypted local database." onClose={() => setAdding(false)}><Loaded from={lookups}>{(data) => data.units.length
      ? <ProductForm product={null} categories={data.categories} units={data.units} onCancel={() => setAdding(false)} onSaved={(saved) => { setAdding(false); notify(`${saved.name} added.`); setOpenId(saved.id); }} />
      : <Empty title="Add a unit first" text="Every product is counted in a base unit, such as Piece. Create one under Categories & units." />}</Loaded></FormPanel>}
    <div className="panel"><div className="table-toolbar"><div><h3>Product list <span className="count">{products.data ? `${products.data.items.length}${products.data.hasMore ? "+" : ""}` : 0}</span></h3><p>Select a product to see its units and prices</p></div>
      <div className="toolbar-actions">
        <input className="search-input" aria-label="Search products" placeholder="Name, SKU or barcode…" value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value })} />
        <select className="search-input" aria-label="Category filter" value={filter.categoryId} onChange={(event) => setFilter({ ...filter, categoryId: event.target.value })}><option value="">All categories</option>{lookups.data?.categories.map((row) => <option key={row.id} value={row.id}>{row.path}</option>)}</select>
        <select className="search-input" aria-label="Status filter" value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="active">Active</option><option value="inactive">Inactive</option><option value="all">All</option></select>
      </div></div>
      <Loaded from={products}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>Product</th><th>Category</th><th>Base unit</th><th>Status</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.name}</strong><small>{row.sku}</small></td><td>{row.categoryName ?? "—"}</td><td>{row.baseUnitName}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td><td className="row-actions"><button className="table-action" onClick={() => setOpenId(row.id)} aria-label={`Open ${row.name}`}>Open</button></td>
      </tr>)}</tbody></table></div>{page.hasMore && <p className="inline-note table-note">Showing the first {page.items.length}. Search or filter to narrow the list.</p>}</>
        : <Empty title={filter === NO_FILTER ? "No products yet" : "No matching products"} text={filter === NO_FILTER ? "Add your first product to start recording stock." : "Try another search or filter."} />}</Loaded>
    </div>
  </section>;
}

function ProductForm({ product, categories, units, onCancel, onSaved }: { product: ProductDetail | null; categories: Category[]; units: Unit[]; onCancel: () => void; onSaved: (product: ProductDetail) => void }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const locked = product?.baseLocked ?? false;
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = {
      sku: textOf(data, "sku"), name: textOf(data, "name"), description: optionalOf(data, "description"), categoryId: optionalOf(data, "categoryId"), reorderLevel: optionalOf(data, "reorderLevel"),
      ...(product ? {} : { barcode: optionalOf(data, "barcode") }),
      // Disabled controls are not in the form data, so locked values come from the record.
      baseUnitId: locked && product ? product.baseUnitId : textOf(data, "baseUnitId"),
      qtyScale: locked && product ? product.qtyScale : Number(textOf(data, "qtyScale")),
    };
    void submit(async () => onSaved(product ? await updateProduct(product.id, product.version, input) : await createProduct(input)));
  }
  return <form className="employee-form" onSubmit={save}>
    <Field label="SKU" error={errorFor("sku")} hint="Your own code. Capital and small letters count as the same."><input name="sku" required maxLength={40} defaultValue={product?.sku ?? ""} /></Field>
    <Field label="Product name" error={errorFor("name")}><input name="name" required maxLength={160} defaultValue={product?.name ?? ""} /></Field>
    <Field label="Category" error={errorFor("categoryId")}><select name="categoryId" defaultValue={product?.categoryId ?? ""}><option value="">No category</option>{categories.filter((row) => row.isActive || row.id === product?.categoryId).map((row) => <option key={row.id} value={row.id}>{row.path}</option>)}</select></Field>
    <Field label="Base unit" error={errorFor("baseUnitId")} hint={locked ? "Fixed: stock, prices or other units depend on it." : "The smallest unit you count this product in."}><select name="baseUnitId" required disabled={locked} defaultValue={product?.baseUnitId ?? ""}><option value="" disabled>Choose unit</option>{units.map((row) => <option key={row.id} value={row.id}>{row.name} ({row.symbol})</option>)}</select></Field>
    <Field label="Quantity decimals" error={errorFor("qtyScale")} hint={locked ? "Fixed with the base unit." : "0 for whole items; 3 for kilograms down to a gram."}><select name="qtyScale" disabled={locked} defaultValue={String(product?.qtyScale ?? 0)}>{[0, 1, 2, 3, 4, 5, 6].map((scale) => <option key={scale} value={scale}>{scale === 0 ? "Whole numbers only" : `${scale} decimal place${scale > 1 ? "s" : ""}`}</option>)}</select></Field>
    <Field label="Buy again when stock falls to" error={errorFor("reorderLevel")} hint="In the base unit, for all your locations together. Leave empty for no reminder."><input name="reorderLevel" inputMode="decimal" defaultValue={product?.reorderLevel ?? ""} /></Field>
    {!product && <Field label="Barcode (optional)" error={errorFor("barcode")} hint="Click here, then scan one unit."><input name="barcode" maxLength={64} autoComplete="off" onKeyDown={scanned} /></Field>}
    <Field label="Description" error={errorFor("description")}><textarea name="description" maxLength={1000} rows={2} defaultValue={product?.description ?? ""} /></Field>
    <FormError failure={failure} shown={["sku", "name", "categoryId", "baseUnitId", "qtyScale", "reorderLevel", "description", "barcode"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onCancel}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : product ? "Save changes" : "Save product"}</button></div>
  </form>;
}

/** A scanner ends with Enter, which would send a half-filled form. */
function scanned(event: KeyboardEvent<HTMLInputElement>) { if (event.key === "Enter") event.preventDefault(); }

/** "1 Carton = 24 Piece", or both sides scaled when a unit is a fraction of the base. */
export function conversionText(unit: ProductUnit, base: string): string {
  return unit.isBase ? "Base unit" : `${unit.factorDen} ${unit.unitName} = ${unit.factorNum} ${base}`;
}

function ProductDetails({ id, access, notify, categories, units, onBack }: { id: string; categories: Category[]; units: Unit[]; onBack: () => void } & ScreenProps) {
  const product = useLoad(() => getProduct(id), [id]);
  const [mode, setMode] = useState<"edit" | "unit" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const edit = access.canEverywhere("product.update");

  return <section className="page-stack">
    <button className="text-button back-link" onClick={onBack}>← All products</button>
    <Loaded from={product}>{(row) => {
      const done = async (text: string) => { setMode(null); await product.reload(); notify(text); };
      return <>
        <PageIntro title={row.name} subtitle={`${row.sku} · ${row.categoryName ?? "No category"}`} action={<div className="toolbar-actions">
          {edit && <button className="button secondary" onClick={() => setMode("edit")}>Edit product</button>}
          {access.canEverywhere("product.deactivate") && <button className="button secondary" onClick={() => setAsk({
            title: `${row.isActive ? "Deactivate" : "Activate"} ${row.name}?`,
            text: row.isActive ? "It can no longer be received or priced. Existing stock can still be moved, counted and adjusted." : "It can be received and priced again.",
            confirm: row.isActive ? "Deactivate" : "Activate", reason: "none",
            run: async () => { await setProductActive(row.id, row.version, !row.isActive); await done(row.isActive ? "Product deactivated." : "Product activated."); },
          })}>{row.isActive ? "Deactivate" : "Activate"}</button>}</div>} />
        {mode === "edit" && <FormPanel title="Edit product" text="Changes are recorded in the audit history." onClose={() => setMode(null)}><ProductForm product={row} categories={categories} units={units} onCancel={() => setMode(null)} onSaved={() => void done("Product updated.")} /></FormPanel>}
        <div className="panel"><dl className="detail-list">
          <div><dt>Status</dt><dd><Status value={row.isActive ? "active" : "inactive"} /></dd></div>
          <div><dt>Base unit</dt><dd>{row.baseUnitName} ({row.baseUnitSymbol})</dd></div>
          <div><dt>Quantity precision</dt><dd>{row.qtyScale === 0 ? "Whole numbers" : `${row.qtyScale} decimal places`}</dd></div>
          <div><dt>Buy again at</dt><dd>{row.reorderLevel ? `${row.reorderLevel} ${row.baseUnitSymbol}` : "No reminder"}</dd></div>
          {row.description && <div className="detail-wide"><dt>Description</dt><dd className="multiline">{row.description}</dd></div>}
        </dl></div>
        {mode === "unit" && <UnitConversionForm product={row} units={units} onClose={() => setMode(null)} onSaved={() => done("Unit added to this product.")} />}
        <div className="panel"><div className="table-toolbar"><div><h3>Units & conversions</h3><p>A conversion never changes once saved. Retire it and add a new one instead.</p></div>{edit && <button className="button primary" onClick={() => setMode("unit")}>＋ Add unit</button>}</div>
          <div className="table-wrap"><table><thead><tr><th>Unit</th><th>Conversion</th><th>Barcode</th><th>Sold in</th><th>Bought in</th><th /></tr></thead><tbody>{row.units.map((unit) => <tr key={unit.id}>
            <td><strong>{unit.unitName}</strong><small>{unit.symbol}</small></td><td>{conversionText(unit, row.baseUnitName)}</td><BarcodeCell key={unit.barcode ?? ""} unit={unit} editable={edit} save={async (code) => { await setProductBarcode(unit.id, code); await done(code ? "Barcode saved." : "Barcode removed."); }} />
            <UseCell label={`Sell in ${unit.unitName}`} on={unit.forSale} editable={edit} change={async (on) => { await setProductUnitUse(unit.id, on, unit.forPurchase); await done("Selling unit updated."); }} />
            <UseCell label={`Buy in ${unit.unitName}`} on={unit.forPurchase} editable={edit} change={async (on) => { await setProductUnitUse(unit.id, unit.forSale, on); await done("Purchase unit updated."); }} />
            <td className="row-actions">{edit && !unit.isBase && <button className="table-action" onClick={() => setAsk({
              title: `Retire ${unit.unitName} for this product?`, text: "Its prices stop applying. Past records keep their original conversion.", confirm: "Retire unit", reason: "none",
              run: async () => { await retireProductUnit(unit.id); await done("Unit retired."); },
            })}>Retire</button>}</td>
          </tr>)}</tbody></table></div>
        </div>
        {access.can("stock.view") && <ProductStock product={row} />}
        {access.can("price.view") && <ProductPrices key={row.units.map((unit) => unit.id).join()} productId={row.id} access={access} notify={notify} />}
      </>;
    }}</Loaded>
    {ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}
  </section>;
}

function BarcodeCell({ unit, editable, save }: { unit: ProductUnit; editable: boolean; save: (code: string | null) => Promise<void> }) {
  const { busy, failure, submit } = useSubmit();
  const [code, setCode] = useState(unit.barcode ?? "");
  const store = () => { if (code.trim() !== (unit.barcode ?? "")) void submit(() => save(code.trim() || null)); };
  if (!editable) return <td>{unit.barcode ?? "—"}</td>;
  return <td><input className="cell-input barcode" aria-label={`Barcode of ${unit.unitName}`} placeholder="Scan or type" value={code} maxLength={64} disabled={busy} autoComplete="off" onChange={(event) => setCode(event.target.value)} onBlur={store} onKeyDown={(event) => { if (event.key === "Enter") { event.preventDefault(); store(); } }} />{failure && <small className="field-error" role="alert">{failure.message}</small>}</td>;
}

function UseCell({ label, on, editable, change }: { label: string; on: boolean; editable: boolean; change: (on: boolean) => Promise<void> }) {
  const { busy, failure, submit } = useSubmit();
  return <td>{editable ? <input type="checkbox" aria-label={label} checked={on} disabled={busy} onChange={(event) => { const next = event.target.checked; void submit(() => change(next)); }} /> : on ? "Yes" : "No"}{failure && <small className="field-error">{failure.message}</small>}</td>;
}

function UnitConversionForm({ product, units, onClose, onSaved }: { product: ProductDetail; units: Unit[]; onClose: () => void; onSaved: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const free = units.filter((unit) => !product.units.some((used) => used.unitId === unit.id));
  const [unitId, setUnitId] = useState(free[0]?.id ?? "");
  const chosen = free.find((unit) => unit.id === unitId);
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { unitId, factorNum: Number(textOf(data, "factorNum")), factorDen: Number(textOf(data, "factorDen")), forSale: data.has("forSale"), forPurchase: data.has("forPurchase"), barcode: optionalOf(data, "barcode") };
    void submit(async () => { await addProductUnit(product.id, input); await onSaved(); });
  }
  return <FormPanel title="Add a unit" text="Enter whole numbers on both sides." onClose={onClose}>
    {free.length ? <form className="employee-form" onSubmit={save}>
      <Field label="Unit"><select value={unitId} onChange={(event) => setUnitId(event.target.value)}>{free.map((unit) => <option key={unit.id} value={unit.id}>{unit.name} ({unit.symbol})</option>)}</select></Field>
      <div className="conversion">
        <Field label={`Number of ${chosen?.name ?? "unit"}`} error={errorFor("factorDen")}><input name="factorDen" type="number" min={1} max={1000000000} step={1} required defaultValue={1} /></Field>
        <span aria-hidden="true">=</span>
        <Field label={`Number of ${product.baseUnitName}`} error={errorFor("factorNum")}><input name="factorNum" type="number" min={1} max={1000000000} step={1} required placeholder="24" /></Field>
      </div>
      <Field label="Barcode (optional)" error={errorFor("barcode")} hint="The code on this pack, not on one piece."><input name="barcode" maxLength={64} autoComplete="off" onKeyDown={scanned} /></Field>
      <label className="check-row"><input type="checkbox" name="forSale" defaultChecked /> Sold in this unit</label>
      <label className="check-row"><input type="checkbox" name="forPurchase" defaultChecked /> Bought in this unit</label>
      <FormError failure={failure} shown={["factorNum", "factorDen", "barcode"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Add unit"}</button></div>
    </form> : <Empty title="No other units" text="This product already uses every unit. Create another under Categories & units." />}
  </FormPanel>;
}

function ProductStock({ product }: { product: ProductDetail }) {
  const stock = useLoad(() => listBalances({ search: product.sku }), [product.sku]);
  return <div className="panel"><div className="panel-heading"><div><h3>Stock by location</h3><p>From posted stock movements</p></div></div>
    <Loaded from={stock}>{(page) => { const rows = page.items.filter((row) => row.productId === product.id); return rows.length ? <div className="table-wrap"><table><thead><tr><th>Location</th><th className="number">On hand</th></tr></thead><tbody>{rows.map((row) => <tr key={row.locationId}><td><strong>{row.locationName}</strong><small>{row.branchName}</small></td><td className="number"><strong>{row.onHand} {row.unit}</strong>{row.equivalent && <small>{row.equivalent}</small>}</td></tr>)}</tbody></table></div> : <p className="empty-inline">No stock on hand.</p>; }}</Loaded>
  </div>;
}

function ProductPrices({ productId, access, notify }: { productId: string; access: Access; notify: (text: string) => void }) {
  const prices = useLoad(() => listPrices(productId), [productId]);
  return <div className="panel"><div className="panel-heading"><div><h3>Prices</h3><p>Current and scheduled. Full history is under Prices.</p></div></div>
    <Loaded from={prices}>{(rows) => <PriceTable prices={rows.filter((row) => row.state === "current" || row.state === "scheduled")} editable={access.canEverywhere("price.update")} onChanged={async (text) => { await prices.reload(); notify(text); }} />}</Loaded>
  </div>;
}
