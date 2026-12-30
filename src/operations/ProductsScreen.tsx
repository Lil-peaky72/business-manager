import { useState, type FormEvent, type KeyboardEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, Status, textOf, optionalOf, useLoad, useSubmit, type Ask } from "../ui";
import {
  addProductUnit, createProduct, getProduct, listBalances, listCategories, listPrices, listProducts, listUnits, retireProductUnit,
  setProductActive, setProductBarcode, setProductUnitUse, updateProduct, type Category, type ProductDetail, type ProductUnit, type Unit,
} from "./api";
import { ImportPanel } from "../importing/ImportPanel";
import type { Access, ScreenProps } from "../access";
import { PriceTable } from "./PricesScreen";
import { say, t } from "../i18n";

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
    <PageIntro title={t("Products")} subtitle={t("The catalogue shared by every branch.")} action={access.canEverywhere("product.create") && <div className="toolbar-actions"><button className="button secondary" onClick={() => { setAdding(false); setImporting(true); }}>{t("Import from Excel")}</button><button className="button primary" onClick={() => { setImporting(false); setAdding(true); }}>{t("＋ Add product")}</button></div>} />
    {importing && <ImportPanel kind="products" onClose={() => setImporting(false)} onDone={(text) => { setImporting(false); notify(text); void products.reload(); void lookups.reload(); }} />}
    {adding && <FormPanel title={t("New product")} text={t("Saved to the encrypted local database.")} onClose={() => setAdding(false)}><Loaded from={lookups}>{(data) => data.units.length
      ? <ProductForm product={null} categories={data.categories} units={data.units} onCancel={() => setAdding(false)} onSaved={(saved) => { setAdding(false); notify(t("{0} added.", saved.name)); setOpenId(saved.id); }} />
      : <Empty title={t("Add a unit first")} text={t("Every product is counted in a base unit, such as Piece. Create one under Categories & units.")} />}</Loaded></FormPanel>}
    <div className="panel"><div className="table-toolbar"><div><h3>{t("Product list")}{" "}<span className="count">{products.data ? `${products.data.items.length}${products.data.hasMore ? "+" : ""}` : 0}</span></h3><p>{t("Select a product to see its units and prices")}</p></div>
      <div className="toolbar-actions">
        <input className="search-input" aria-label={t("Search products")} placeholder={t("Name, SKU or barcode…")} value={filter.search} onChange={(event) => setFilter({ ...filter, search: event.target.value })} />
        <select className="search-input" aria-label={t("Category filter")} value={filter.categoryId} onChange={(event) => setFilter({ ...filter, categoryId: event.target.value })}><option value="">{t("All categories")}</option>{lookups.data?.categories.map((row) => <option key={row.id} value={row.id}>{row.path}</option>)}</select>
        <select className="search-input" aria-label={t("Status filter")} value={filter.status} onChange={(event) => setFilter({ ...filter, status: event.target.value })}><option value="active">{t("Active")}</option><option value="inactive">{t("Inactive")}</option><option value="all">{t("All")}</option></select>
      </div></div>
      <Loaded from={products}>{(page) => page.items.length ? <><div className="table-wrap"><table><thead><tr><th>{t("Product")}</th><th>{t("Category")}</th><th>{t("Base unit")}</th><th>{t("Status")}</th><th /></tr></thead><tbody>{page.items.map((row) => <tr key={row.id}>
        <td><strong>{row.name}</strong><small>{row.sku}</small></td><td>{row.categoryName ?? "—"}</td><td>{row.baseUnitName}</td><td><Status value={row.isActive ? "active" : "inactive"} /></td><td className="row-actions"><button className="table-action" onClick={() => setOpenId(row.id)} aria-label={t("Open {0}", row.name)}>{t("Open")}</button></td>
      </tr>)}</tbody></table></div>{page.hasMore && <p className="inline-note table-note">{t("Showing the first {0}. Search or filter to narrow the list.", page.items.length)}</p>}</>
        : <Empty title={filter === NO_FILTER ? t("No products yet") : t("No matching products")} text={filter === NO_FILTER ? t("Add your first product to start recording stock.") : t("Try another search or filter.")} />}</Loaded>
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
    <Field label="SKU" error={errorFor("sku")} hint={t("Your own code. Capital and small letters count as the same.")}><input name="sku" required maxLength={40} defaultValue={product?.sku ?? ""} /></Field>
    <Field label={t("Product name")} error={errorFor("name")}><input name="name" required maxLength={160} defaultValue={product?.name ?? ""} /></Field>
    <Field label={t("Category")} error={errorFor("categoryId")}><select name="categoryId" defaultValue={product?.categoryId ?? ""}><option value="">{t("No category")}</option>{categories.filter((row) => row.isActive || row.id === product?.categoryId).map((row) => <option key={row.id} value={row.id}>{row.path}</option>)}</select></Field>
    <Field label={t("Base unit")} error={errorFor("baseUnitId")} hint={locked ? t("Fixed: stock, prices or other units depend on it.") : t("The smallest unit you count this product in.")}><select name="baseUnitId" required disabled={locked} defaultValue={product?.baseUnitId ?? ""}><option value="" disabled>{t("Choose unit")}</option>{units.map((row) => <option key={row.id} value={row.id}>{row.name} ({row.symbol})</option>)}</select></Field>
    <Field label={t("Quantity decimals")} error={errorFor("qtyScale")} hint={locked ? t("Fixed with the base unit.") : t("0 for whole items; 3 for kilograms down to a gram.")}><select name="qtyScale" disabled={locked} defaultValue={String(product?.qtyScale ?? 0)}>{[0, 1, 2, 3, 4, 5, 6].map((scale) => <option key={scale} value={scale}>{scale === 0 ? t("Whole numbers only") : (scale > 1 ? t("{0} decimal places", scale) : t("{0} decimal place", scale))}</option>)}</select></Field>
    <Field label={t("Buy again when stock falls to")} error={errorFor("reorderLevel")} hint={t("In the base unit, for all your locations together. Leave empty for no reminder.")}><input name="reorderLevel" inputMode="decimal" defaultValue={product?.reorderLevel ?? ""} /></Field>
    {!product && <Field label={t("Barcode (optional)")} error={errorFor("barcode")} hint={t("Click here, then scan one unit.")}><input name="barcode" maxLength={64} autoComplete="off" onKeyDown={scanned} /></Field>}
    <Field label={t("Description")} error={errorFor("description")}><textarea name="description" maxLength={1000} rows={2} defaultValue={product?.description ?? ""} /></Field>
    <FormError failure={failure} shown={["sku", "name", "categoryId", "baseUnitId", "qtyScale", "reorderLevel", "description", "barcode"]} />
    <div className="form-actions"><button type="button" className="button secondary" onClick={onCancel}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : product ? t("Save changes") : t("Save product")}</button></div>
  </form>;
}

/** A scanner ends with Enter, which would send a half-filled form. */
function scanned(event: KeyboardEvent<HTMLInputElement>) { if (event.key === "Enter") event.preventDefault(); }

/** "1 Carton = 24 Piece", or both sides scaled when a unit is a fraction of the base. */
export function conversionText(unit: ProductUnit, base: string): string {
  return unit.isBase ? t("Base unit") : `${unit.factorDen} ${unit.unitName} = ${unit.factorNum} ${base}`;
}

function ProductDetails({ id, access, notify, categories, units, onBack }: { id: string; categories: Category[]; units: Unit[]; onBack: () => void } & ScreenProps) {
  const product = useLoad(() => getProduct(id), [id]);
  const [mode, setMode] = useState<"edit" | "unit" | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const edit = access.canEverywhere("product.update");

  return <section className="page-stack">
    <button className="text-button back-link" onClick={onBack}>{t("← All products")}</button>
    <Loaded from={product}>{(row) => {
      const done = async (text: string) => { setMode(null); await product.reload(); notify(text); };
      return <>
        <PageIntro title={row.name} subtitle={`${row.sku} · ${row.categoryName ?? t("No category")}`} action={<div className="toolbar-actions">
          {edit && <button className="button secondary" onClick={() => setMode("edit")}>{t("Edit product")}</button>}
          {access.canEverywhere("product.deactivate") && <button className="button secondary" onClick={() => setAsk({
            title: `${row.isActive ? t("Deactivate") : t("Activate")} ${row.name}?`,
            text: row.isActive ? t("It can no longer be received or priced. Existing stock can still be moved, counted and adjusted.") : t("It can be received and priced again."),
            confirm: row.isActive ? t("Deactivate") : t("Activate"), reason: "none",
            run: async () => { await setProductActive(row.id, row.version, !row.isActive); await done(row.isActive ? t("Product deactivated.") : t("Product activated.")); },
          })}>{row.isActive ? t("Deactivate") : t("Activate")}</button>}</div>} />
        {mode === "edit" && <FormPanel title={t("Edit product")} text={t("Changes are recorded in the audit history.")} onClose={() => setMode(null)}><ProductForm product={row} categories={categories} units={units} onCancel={() => setMode(null)} onSaved={() => void done(t("Product updated."))} /></FormPanel>}
        <div className="panel"><dl className="detail-list">
          <div><dt>{t("Status")}</dt><dd><Status value={row.isActive ? "active" : "inactive"} /></dd></div>
          <div><dt>{t("Base unit")}</dt><dd>{row.baseUnitName} ({row.baseUnitSymbol})</dd></div>
          <div><dt>{t("Quantity precision")}</dt><dd>{row.qtyScale === 0 ? t("Whole numbers") : t("{0} decimal places", row.qtyScale)}</dd></div>
          <div><dt>{t("Buy again at")}</dt><dd>{row.reorderLevel ? `${row.reorderLevel} ${row.baseUnitSymbol}` : t("No reminder")}</dd></div>
          {row.description && <div className="detail-wide"><dt>{t("Description")}</dt><dd className="multiline">{row.description}</dd></div>}
        </dl></div>
        {mode === "unit" && <UnitConversionForm product={row} units={units} onClose={() => setMode(null)} onSaved={() => done(t("Unit added to this product."))} />}
        <div className="panel"><div className="table-toolbar"><div><h3>{t("Units & conversions")}</h3><p>{t("A conversion never changes once saved. Retire it and add a new one instead.")}</p></div>{edit && <button className="button primary" onClick={() => setMode("unit")}>{t("＋ Add unit")}</button>}</div>
          <div className="table-wrap"><table><thead><tr><th>{t("Unit")}</th><th>{t("Conversion")}</th><th>{t("Barcode")}</th><th>{t("Sold in")}</th><th>{t("Bought in")}</th><th /></tr></thead><tbody>{row.units.map((unit) => <tr key={unit.id}>
            <td><strong>{unit.unitName}</strong><small>{unit.symbol}</small></td><td>{conversionText(unit, row.baseUnitName)}</td><BarcodeCell key={unit.barcode ?? ""} unit={unit} editable={edit} save={async (code) => { await setProductBarcode(unit.id, code); await done(code ? t("Barcode saved.") : t("Barcode removed.")); }} />
            <UseCell label={t("Sell in {0}", unit.unitName)} on={unit.forSale} editable={edit} change={async (on) => { await setProductUnitUse(unit.id, on, unit.forPurchase); await done(t("Selling unit updated.")); }} />
            <UseCell label={t("Buy in {0}", unit.unitName)} on={unit.forPurchase} editable={edit} change={async (on) => { await setProductUnitUse(unit.id, unit.forSale, on); await done(t("Purchase unit updated.")); }} />
            <td className="row-actions">{edit && !unit.isBase && <button className="table-action" onClick={() => setAsk({
              title: t("Retire {0} for this product?", unit.unitName), text: t("Its prices stop applying. Past records keep their original conversion."), confirm: t("Retire unit"), reason: "none",
              run: async () => { await retireProductUnit(unit.id); await done(t("Unit retired.")); },
            })}>{t("Retire")}</button>}</td>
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
  return <td><input className="cell-input barcode" aria-label={t("Barcode of {0}", unit.unitName)} placeholder={t("Scan or type")} value={code} maxLength={64} disabled={busy} autoComplete="off" onChange={(event) => setCode(event.target.value)} onBlur={store} onKeyDown={(event) => { if (event.key === "Enter") { event.preventDefault(); store(); } }} />{failure && <small className="field-error" role="alert">{say(failure.message)}</small>}</td>;
}

function UseCell({ label, on, editable, change }: { label: string; on: boolean; editable: boolean; change: (on: boolean) => Promise<void> }) {
  const { busy, failure, submit } = useSubmit();
  return <td>{editable ? <input type="checkbox" aria-label={label} checked={on} disabled={busy} onChange={(event) => { const next = event.target.checked; void submit(() => change(next)); }} /> : on ? t("Yes") : t("No")}{failure && <small className="field-error">{say(failure.message)}</small>}</td>;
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
  return <FormPanel title={t("Add a unit")} text={t("Enter whole numbers on both sides.")} onClose={onClose}>
    {free.length ? <form className="employee-form" onSubmit={save}>
      <Field label={t("Unit")}><select value={unitId} onChange={(event) => setUnitId(event.target.value)}>{free.map((unit) => <option key={unit.id} value={unit.id}>{unit.name} ({unit.symbol})</option>)}</select></Field>
      <div className="conversion">
        <Field label={t("Number of {0}", chosen?.name ?? t("unit"))} error={errorFor("factorDen")}><input name="factorDen" type="number" min={1} max={1000000000} step={1} required defaultValue={1} /></Field>
        <span aria-hidden="true">=</span>
        <Field label={t("Number of {0}", product.baseUnitName)} error={errorFor("factorNum")}><input name="factorNum" type="number" min={1} max={1000000000} step={1} required placeholder="24" /></Field>
      </div>
      <Field label={t("Barcode (optional)")} error={errorFor("barcode")} hint={t("The code on this pack, not on one piece.")}><input name="barcode" maxLength={64} autoComplete="off" onKeyDown={scanned} /></Field>
      <label className="check-row"><input type="checkbox" name="forSale" defaultChecked />{" "}{t("Sold in this unit")}</label>
      <label className="check-row"><input type="checkbox" name="forPurchase" defaultChecked />{" "}{t("Bought in this unit")}</label>
      <FormError failure={failure} shown={["factorNum", "factorDen", "barcode"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Add unit")}</button></div>
    </form> : <Empty title={t("No other units")} text={t("This product already uses every unit. Create another under Categories & units.")} />}
  </FormPanel>;
}

function ProductStock({ product }: { product: ProductDetail }) {
  const stock = useLoad(() => listBalances({ search: product.sku }), [product.sku]);
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Stock by location")}</h3><p>{t("From posted stock movements")}</p></div></div>
    <Loaded from={stock}>{(page) => { const rows = page.items.filter((row) => row.productId === product.id); return rows.length ? <div className="table-wrap"><table><thead><tr><th>{t("Location")}</th><th className="number">{t("On hand")}</th></tr></thead><tbody>{rows.map((row) => <tr key={row.locationId}><td><strong>{row.locationName}</strong><small>{row.branchName}</small></td><td className="number"><strong>{row.onHand} {row.unit}</strong>{row.equivalent && <small>{row.equivalent}</small>}</td></tr>)}</tbody></table></div> : <p className="empty-inline">{t("No stock on hand.")}</p>; }}</Loaded>
  </div>;
}

function ProductPrices({ productId, access, notify }: { productId: string; access: Access; notify: (text: string) => void }) {
  const prices = useLoad(() => listPrices(productId), [productId]);
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Prices")}</h3><p>{t("Current and scheduled. Full history is under Prices.")}</p></div></div>
    <Loaded from={prices}>{(rows) => <PriceTable prices={rows.filter((row) => row.state === "current" || row.state === "scheduled")} editable={access.canEverywhere("price.update")} onChanged={async (text) => { await prices.reload(); notify(text); }} />}</Loaded>
  </div>;
}
