import { useState } from "react";
import type { ScreenProps } from "../access";
import { ModuleTabs } from "../ui";
import { LocationsScreen } from "./LocationsScreen";
import { StockScreen } from "./StockScreen";
import { t } from "../i18n";

/** Inventory: stock and where it is kept. `tab` may also name a stock view, such as "entries". */
export function InventoryModule({ tab, ...props }: ScreenProps & { tab?: string | undefined }) {
  const { can } = props.access;
  const tabs = [
    ...(["stock.view", "stock.receive", "stock.transfer", "stock.count", "stock.adjust.create", "stock.adjust.approve"].some(can) ? [{ id: "stock", label: t("Stock") }] : []),
    ...(can("warehouse.view") || can("warehouse.manage") ? [{ id: "locations", label: t("Warehouses & locations") }] : []),
  ];
  const [chosen, setChosen] = useState(tab === "locations" ? "locations" : "stock");
  const current = tabs.some((item) => item.id === chosen) ? chosen : tabs[0]?.id ?? "";
  return <div className="module">
    <ModuleTabs label={t("Inventory")} tabs={tabs} current={current} onSelect={setChosen} />
    {current === "stock" && <StockScreen {...props} view={tab} />}
    {current === "locations" && <LocationsScreen {...props} />}
  </div>;
}
