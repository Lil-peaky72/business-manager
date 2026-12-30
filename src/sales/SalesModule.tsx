import { useState } from "react";
import type { ScreenProps } from "../access";
import { CategoriesScreen } from "../operations/CategoriesScreen";
import { PricesScreen } from "../operations/PricesScreen";
import { ProductsScreen } from "../operations/ProductsScreen";
import { ModuleTabs } from "../ui";
import type { Sale } from "./api";
import { NewSale } from "./NewSale";
import { SaleDetails } from "./SaleDetails";
import { SalesHistory } from "./SalesHistory";

/** Sales & Products. `tab` and `id` open a record directly, from search or the dashboard. */
export function SalesModule({ tab, id, ...props }: ScreenProps & { tab?: string | undefined; id?: string | undefined }) {
  const { can } = props.access;
  const sells = can("sale.create");
  const tabs = [
    ...(sells && can("product.view") ? [{ id: "new", label: "New sale" }] : []),
    ...(can("sale.view") || sells || can("sale.post") ? [{ id: "history", label: "Sales history" }] : []),
    ...(can("product.view") ? [{ id: "products", label: "Products" }, { id: "categories", label: "Categories & units" }] : []),
    ...(can("price.view") ? [{ id: "prices", label: "Prices" }] : []),
  ];
  const [chosen, setChosen] = useState(tab === "add-product" ? "products" : tab ?? "new");
  const [saleId, setSaleId] = useState<string | null>(tab === "history" ? id ?? null : null);
  const [draft, setDraft] = useState<Sale | null>(null);
  const current = tabs.some((item) => item.id === chosen) ? chosen : tabs[0]?.id ?? "";
  const select = (next: string) => { setChosen(next); setSaleId(null); setDraft(null); };
  const saved = (sale: Sale, text: string) => { setDraft(null); setChosen("history"); setSaleId(sale.id); props.notify(text); };

  return <div className="module">
    <ModuleTabs label="Sales and products" tabs={tabs} current={current} onSelect={select} />
    {current === "new" && <NewSale {...props} onSaved={saved} />}
    {current === "history" && (draft ? <NewSale key={draft.id} {...props} draft={draft} onSaved={saved} />
      : saleId ? <SaleDetails key={saleId} {...props} id={saleId} onBack={() => setSaleId(null)} onEdit={setDraft} />
      : <SalesHistory currency={props.access.me.currency} onOpen={setSaleId} />)}
    {current === "products" && <ProductsScreen {...props} id={tab === "products" ? id : undefined} adding={tab === "add-product"} />}
    {current === "categories" && <CategoriesScreen {...props} />}
    {current === "prices" && <PricesScreen {...props} />}
  </div>;
}
