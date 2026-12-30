import { useState, type FormEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, longDate, Pill, textOf, optionalOf, useLoad, useSubmit, type Ask, type Tone } from "../ui";
import { applicablePrice, listPrices, newRequestId, productOptions, removePrice, setPrice, type AppliedPrice, type Price, type ProductOption } from "./api";
import type { ScreenProps } from "../access";
import { ProductPicker } from "./ProductPicker";

const states: Record<Price["state"], [Tone, string]> = {
  current: ["good", "Current"], scheduled: ["wait", "Scheduled"], ended: ["plain", "Ended"], cancelled: ["bad", "Removed"], retired_unit: ["plain", "Unit retired"],
};

export function PricesScreen({ access, notify }: ScreenProps) {
  const options = useLoad(productOptions, []);
  const [product, setProduct] = useState<ProductOption | null>(null);
  const [adding, setAdding] = useState(false);
  const [history, setHistory] = useState(false);
  const prices = useLoad(async () => (product ? listPrices(product.id) : []), [product?.id]);
  const edit = access.canEverywhere("price.update");

  return <section className="page-stack">
    <PageIntro title="Prices" subtitle={`Wholesale prices in ${access.me.currency}, per selling unit, with quantity breaks and effective dates.`} />
    <div className="panel"><Loaded from={options}>{(rows) => rows.length ? <div className="picker-row"><Field label="Product"><ProductPicker label="Product" options={rows} value={product} onChange={(next) => { setProduct(next); setAdding(false); }} /></Field></div>
      : <Empty title="No products yet" text="Add a product before setting prices." />}</Loaded></div>
    {!product && Boolean(options.data?.length) && <div className="panel"><Empty title="Choose a product" text="Its prices for each selling unit appear here, and you can set new ones." /></div>}
    {product && <>
      {adding && <PriceForm key={product.id} product={product} today={access.me.today} currency={access.me.currency} onClose={() => setAdding(false)} onSaved={async () => { setAdding(false); await prices.reload(); notify("Price saved."); }} />}
      <div className="panel"><div className="table-toolbar"><div><h3>{product.name}</h3><p>Amounts are never edited; a new price replaces the old one from its start date</p></div>
        <div className="toolbar-actions"><label className="check-row"><input type="checkbox" checked={history} onChange={(event) => setHistory(event.target.checked)} /> Show history</label>{edit && product.isActive && <button className="button primary" onClick={() => setAdding(true)}>＋ Set price</button>}</div></div>
        <Loaded from={prices}>{(rows) => <PriceTable prices={history ? rows : rows.filter((row) => row.state === "current" || row.state === "scheduled")} editable={edit} onChanged={async (text) => { await prices.reload(); notify(text); }} />}</Loaded>
      </div>
      <PriceCheck key={`check-${product.id}`} product={product} today={access.me.today} />
    </>}
  </section>;
}

export function PriceTable({ prices, editable, onChanged }: { prices: Price[]; editable: boolean; onChanged: (text: string) => Promise<void> }) {
  const [ask, setAsk] = useState<Ask | null>(null);
  if (!prices.length) return <Empty title="No prices" text="No price is set for this product yet." />;
  return <><div className="table-wrap"><table><thead><tr><th>Unit</th><th>From quantity</th><th className="number">Price per unit</th><th>Applies</th><th>Status</th><th>Set by</th><th /></tr></thead><tbody>{prices.map((price) => {
    const [tone, label] = states[price.state];
    return <tr key={price.id}><td><strong>{price.unitName}</strong></td><td>{price.isDefault ? "Default price" : `${price.minQuantity} or more`}</td><td className="number"><strong>{price.currency} {price.unitPrice}</strong></td>
      <td>{longDate(price.validFrom)}<small>{price.validTo ? `to ${longDate(price.validTo)}` : "until changed"}</small></td><td><Pill tone={tone}>{label}</Pill>{price.cancelReason && <small>{price.cancelReason}</small>}</td><td>{price.createdByName}</td>
      <td className="row-actions">{editable && (price.state === "current" || price.state === "scheduled") && <button className="table-action" onClick={() => setAsk({
        title: `Remove this ${price.unitName} price?`, text: price.state === "current" ? "It stops applying from today. Its history is kept." : "It will not take effect. Its history is kept.", confirm: "Remove price", reason: "required",
        run: async (reason) => { await removePrice(price.id, reason); await onChanged("Price removed."); },
      })}>Remove</button>}</td></tr>;
  })}</tbody></table></div>{ask && <ConfirmDialog ask={ask} onClose={() => setAsk(null)} />}</>;
}

function PriceForm({ product, today, currency, onClose, onSaved }: { product: ProductOption; today: string; currency: string; onClose: () => void; onSaved: () => Promise<void> }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [requestId] = useState(newRequestId);
  const units = product.units.filter((unit) => unit.forSale);
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const input = { productUnitId: textOf(data, "productUnitId"), minQuantity: optionalOf(data, "minQuantity"), unitPrice: textOf(data, "unitPrice"), validFrom: textOf(data, "validFrom"), validTo: optionalOf(data, "validTo") };
    void submit(async () => { await setPrice(requestId, input); await onSaved(); });
  }
  return <FormPanel title="Set a price" text="With an end date, the earlier price returns the day after." onClose={onClose}>
    {units.length ? <form className="employee-form" onSubmit={save}>
      <Field label="Selling unit" error={errorFor("productUnitId")}><select name="productUnitId">{units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>)}</select></Field>
      <Field label={`Price per unit (${currency})`} error={errorFor("unitPrice")}><input name="unitPrice" inputMode="decimal" required placeholder="14,000" /></Field>
      <Field label="Minimum quantity" error={errorFor("minQuantity")} hint="Leave empty for the default price."><input name="minQuantity" inputMode="decimal" placeholder="Any quantity" /></Field>
      <Field label="Starts" error={errorFor("validFrom")}><input name="validFrom" type="date" required min={today} defaultValue={today} /></Field>
      <Field label="Ends (optional)" error={errorFor("validTo")}><input name="validTo" type="date" min={today} /></Field>
      <FormError failure={failure} shown={["productUnitId", "unitPrice", "minQuantity", "validFrom", "validTo"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary" disabled={busy}>{busy ? "Saving…" : "Save price"}</button></div>
    </form> : <Empty title="No selling unit" text="Mark at least one of this product's units as sold in, on the product page." />}
  </FormPanel>;
}

function PriceCheck({ product, today }: { product: ProductOption; today: string }) {
  const { busy, failure, submit, errorFor } = useSubmit();
  const [answer, setAnswer] = useState<{ price: AppliedPrice | null } | null>(null);
  function check(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    setAnswer(null);
    void submit(async () => setAnswer({ price: await applicablePrice(textOf(data, "unit"), textOf(data, "quantity"), optionalOf(data, "date")) }));
  }
  return <div className="panel"><div className="panel-heading"><div><h3>Check a price</h3><p>Which price applies to a quantity on a date</p></div></div>
    <form className="inline-create price-check" onSubmit={check}>
      <Field label="Unit"><select name="unit">{product.units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>)}</select></Field>
      <Field label="Quantity" error={errorFor("quantity")}><input name="quantity" inputMode="decimal" required defaultValue="1" /></Field>
      <Field label="Date" error={errorFor("date")}><input name="date" type="date" defaultValue={today} /></Field>
      <button className="button secondary" disabled={busy}>Check</button>
    </form>
    <FormError failure={failure} shown={["quantity", "date"]} />
    {answer && <p className="check-answer" role="status">{answer.price ? <><strong>{answer.price.currency} {answer.price.unitPrice}</strong> per {answer.price.unitName} · {answer.price.isDefault ? "default price" : `price for ${answer.price.minQuantity} or more`}</> : "No price applies to that quantity and date."}</p>}
  </div>;
}
