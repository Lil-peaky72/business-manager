import { useState } from "react";
import type { ScreenProps } from "../access";
import { ModuleTabs } from "../ui";
import { DeliveriesScreen } from "./DeliveriesScreen";
import { InvoicesScreen } from "./InvoicesScreen";
import { OrdersScreen } from "./OrdersScreen";
import { PaymentsScreen } from "./PaymentsScreen";
import { SuppliersScreen } from "./SuppliersScreen";
import { t } from "../i18n";

const tabs = [
  { id: "orders", label: t("Purchase orders") }, { id: "deliveries", label: t("Deliveries") }, { id: "invoices", label: t("Supplier invoices") },
  { id: "payments", label: t("Payments & credits") }, { id: "suppliers", label: t("Suppliers") },
];

/** Purchasing. `tab` and `id` open one record, from search, an alert or another screen. */
export function PurchasingModule({ tab, id, ...props }: ScreenProps & { tab?: string | undefined; id?: string | undefined }) {
  const [place, setPlace] = useState({ tab: tabs.some((item) => item.id === tab) ? tab! : "orders", id: id ?? null as string | null, visit: 0 });
  const open = (next: string, record: string | null = null) => setPlace((old) => ({ tab: next, id: record, visit: old.visit + 1 }));
  const shared = { ...props, open, startId: place.id };
  return <div className="module">
    <ModuleTabs label={t("Purchasing")} tabs={tabs} current={place.tab} onSelect={(next) => open(next)} />
    {place.tab === "orders" && <OrdersScreen key={place.visit} {...shared} />}
    {place.tab === "deliveries" && <DeliveriesScreen key={place.visit} {...shared} />}
    {place.tab === "invoices" && <InvoicesScreen key={place.visit} {...shared} />}
    {place.tab === "payments" && <PaymentsScreen key={place.visit} {...shared} />}
    {place.tab === "suppliers" && <SuppliersScreen key={place.visit} {...shared} />}
  </div>;
}
/** What each purchasing screen receives: `startId` is the record to show first. */
export type PurchasingProps = ScreenProps & { open: (tab: string, id?: string | null) => void; startId: string | null };
