import { useState } from "react";
import { Empty, Loaded, useLoad } from "../ui";
import { myPermissions, type MyPermissions } from "./api";
import { CategoriesScreen } from "./CategoriesScreen";
import { LocationsScreen } from "./LocationsScreen";
import { PricesScreen } from "./PricesScreen";
import { ProductsScreen } from "./ProductsScreen";
import { StockScreen } from "./StockScreen";

export type Access = { me: MyPermissions; can: (code: string) => boolean; canEverywhere: (code: string) => boolean };
export type ScreenProps = { access: Access; notify: (text: string) => void };

const tabs = [
  { id: "stock", label: "Stock", needs: ["stock.view", "stock.receive", "stock.transfer", "stock.count", "stock.adjust.create", "stock.adjust.approve"], Screen: StockScreen },
  { id: "products", label: "Products", needs: ["product.view"], Screen: ProductsScreen },
  { id: "categories", label: "Categories & units", needs: ["product.view"], Screen: CategoriesScreen },
  { id: "prices", label: "Prices", needs: ["price.view"], Screen: PricesScreen },
  { id: "locations", label: "Warehouses & locations", needs: ["warehouse.view", "warehouse.manage"], Screen: LocationsScreen },
] as const;

/** Products & Inventory. Tabs follow the signed-in user's permissions; Rust enforces them. */
export function InventoryModule({ notify, onNavigate }: { notify: (text: string) => void; onNavigate: () => void }) {
  const me = useLoad(myPermissions, []);
  const [tab, setTab] = useState<string>("stock");
  return <Loaded from={me}>{(granted) => {
    const access: Access = { me: granted, can: (code) => granted.any.includes(code), canEverywhere: (code) => granted.businessWide.includes(code) };
    const visible = tabs.filter((item) => item.needs.some(access.can));
    const current = visible.find((item) => item.id === tab) ?? visible[0];
    if (!current) return <div className="panel"><Empty title="No access to products or stock" text="Your role does not include this area. The business owner can change role permissions." /></div>;
    return <div className="module">
      <div className="module-tabs" role="tablist" aria-label="Products and inventory">{visible.map((item) => <button key={item.id} role="tab" aria-selected={item === current} className={item === current ? "selected" : ""} onClick={() => { setTab(item.id); onNavigate(); }}>{item.label}</button>)}</div>
      <current.Screen access={access} notify={notify} />
    </div>;
  }}</Loaded>;
}
