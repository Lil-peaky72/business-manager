import { useState, type FormEvent } from "react";
import { ConfirmDialog, Empty, Field, FormError, FormPanel, Loaded, PageIntro, longDate, Pill, textOf, optionalOf, useLoad, useSubmit, type Ask, type Tone } from "../ui";
import { applicablePrice, listPrices, newRequestId, productOptions, removePrice, setPrice, type AppliedPrice, type Price, type ProductOption } from "./api";
import type { ScreenProps } from "../access";
import { ProductPicker } from "./ProductPicker";
import { t } from "../i18n";

const states: Record<Price["state"], [Tone, string]> = {
  current: ["good", t("Current")], scheduled: ["wait", t("Scheduled")], ended: ["plain", t("Ended")], cancelled: ["bad", t("Removed")], retired_unit: ["plain", t("Unit retired")],
};

export function PricesScreen({ access, notify }: ScreenProps) {
  const options = useLoad(productOptions, []);
  const [product, setProduct] = useState<ProductOption | null>(null);
  const [adding, setAdding] = useState(false);
  const [history, setHistory] = useState(false);
  const prices = useLoad(async () => (product ? listPrices(product.id) : []), [product?.id]);
  const edit = access.canEverywhere("price.update");

  return <section className="page-stack">
    <PageIntro title={t("Prices")} subtitle={t("Wholesale prices in {0}, per selling unit, with quantity breaks and effective dates.", access.me.currency)} />
    <div className="panel"><Loaded from={options}>{(rows) => rows.length ? <div className="picker-row"><Field label={t("Product")}><ProductPicker label={t("Product")} options={rows} value={product} onChange={(next) => { setProduct(next); setAdding(false); }} /></Field></div>
      : <Empty title={t("No products yet")} text={t("Add a product before setting prices.")} />}</Loaded></div>
    {!product && Boolean(options.data?.length) && <div className="panel"><Empty title={t("Choose a product")} text={t("Its prices for each selling unit appear here, and you can set new ones.")} /></div>}
    {product && <>
      {adding && <PriceForm key={product.id} product={product} today={access.me.today} currency={access.me.currency} onClose={() => setAdding(false)} onSaved={async () => { setAdding(false); await prices.reload(); notify(t("Price saved.")); }} />}
      <div className="panel"><div className="table-toolbar"><div><h3>{product.name}</h3><p>{t("Amounts are never edited; a new price replaces the old one from its start date")}</p></div>
        <div className="toolbar-actions"><label className="check-row"><input type="checkbox" checked={history} onChange={(event) => setHistory(event.target.checked)} />{" "}{t("Show history")}</label>{edit && product.isActive && <button className="button primary" onClick={() => setAdding(true)}>{t("＋ Set price")}</button>}</div></div>
        <Loaded from={prices}>{(rows) => <PriceTable prices={history ? rows : rows.filter((row) => row.state === "current" || row.state === "scheduled")} editable={edit} onChanged={async (text) => { await prices.reload(); notify(text); }} />}</Loaded>
      </div>
      <PriceCheck key={`check-${product.id}`} product={product} today={access.me.today} />
    </>}
  </section>;
}

export function PriceTable({ prices, editable, onChanged }: { prices: Price[]; editable: boolean; onChanged: (text: string) => Promise<void> }) {
  const [ask, setAsk] = useState<Ask | null>(null);
  if (!prices.length) return <Empty title={t("No prices")} text={t("No price is set for this product yet.")} />;
  return <><div className="table-wrap"><table><thead><tr><th>{t("Unit")}</th><th>{t("From quantity")}</th><th className="number">{t("Price per unit")}</th><th>{t("Applies")}</th><th>{t("Status")}</th><th>{t("Set by")}</th><th /></tr></thead><tbody>{prices.map((price) => {
    const [tone, label] = states[price.state];
    return <tr key={price.id}><td><strong>{price.unitName}</strong></td><td>{price.isDefault ? t("Default price") : t("{0} or more", price.minQuantity)}</td><td className="number"><strong>{price.currency} {price.unitPrice}</strong></td>
      <td>{longDate(price.validFrom)}<small>{price.validTo ? t("to {0}", longDate(price.validTo)) : t("until changed")}</small></td><td><Pill tone={tone}>{label}</Pill>{price.cancelReason && <small>{price.cancelReason}</small>}</td><td>{price.createdByName}</td>
      <td className="row-actions">{editable && (price.state === "current" || price.state === "scheduled") && <button className="table-action" onClick={() => setAsk({
        title: t("Remove this {0} price?", price.unitName), text: price.state === "current" ? t("It stops applying from today. Its history is kept.") : t("It will not take effect. Its history is kept."), confirm: t("Remove price"), reason: "required",
        run: async (reason) => { await removePrice(price.id, reason); await onChanged(t("Price removed.")); },
      })}>{t("Remove")}</button>}</td></tr>;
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
  return <FormPanel title={t("Set a price")} text={t("With an end date, the earlier price returns the day after.")} onClose={onClose}>
    {units.length ? <form className="employee-form" onSubmit={save}>
      <Field label={t("Selling unit")} error={errorFor("productUnitId")}><select name="productUnitId">{units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>)}</select></Field>
      <Field label={t("Price per unit ({0})", currency)} error={errorFor("unitPrice")}><input name="unitPrice" inputMode="decimal" required placeholder="14,000" /></Field>
      <Field label={t("Minimum quantity")} error={errorFor("minQuantity")} hint={t("Leave empty for the default price.")}><input name="minQuantity" inputMode="decimal" placeholder={t("Any quantity")} /></Field>
      <Field label={t("Starts")} error={errorFor("validFrom")}><input name="validFrom" type="date" required min={today} defaultValue={today} /></Field>
      <Field label={t("Ends (optional)")} error={errorFor("validTo")}><input name="validTo" type="date" min={today} /></Field>
      <FormError failure={failure} shown={["productUnitId", "unitPrice", "minQuantity", "validFrom", "validTo"]} />
      <div className="form-actions"><button type="button" className="button secondary" onClick={onClose}>{t("Cancel")}</button><button className="button primary" disabled={busy}>{busy ? t("Saving…") : t("Save price")}</button></div>
    </form> : <Empty title={t("No selling unit")} text={t("Mark at least one of this product's units as sold in, on the product page.")} />}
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
  return <div className="panel"><div className="panel-heading"><div><h3>{t("Check a price")}</h3><p>{t("Which price applies to a quantity on a date")}</p></div></div>
    <form className="inline-create price-check" onSubmit={check}>
      <Field label={t("Unit")}><select name="unit">{product.units.map((unit) => <option key={unit.id} value={unit.id}>{unit.unitName}</option>)}</select></Field>
      <Field label={t("Quantity")} error={errorFor("quantity")}><input name="quantity" inputMode="decimal" required defaultValue="1" /></Field>
      <Field label={t("Date")} error={errorFor("date")}><input name="date" type="date" defaultValue={today} /></Field>
      <button className="button secondary" disabled={busy}>{t("Check")}</button>
    </form>
    <FormError failure={failure} shown={["quantity", "date"]} />
    {answer && <p className="check-answer" role="status">{answer.price ? <><strong>{answer.price.currency} {answer.price.unitPrice}</strong>{" "}{t("per {0} · {1}", answer.price.unitName, answer.price.isDefault ? t("default price") : t("price for {0} or more", answer.price.minQuantity))}</> : t("No price applies to that quantity and date.")}</p>}
  </div>;
}
