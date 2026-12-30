import { useState } from "react";
import type { ScreenProps } from "../access";
import { ModuleTabs } from "../ui";
import { AccountsScreen } from "./AccountsScreen";
import { CountsScreen } from "./CountsScreen";
import { ExpensesScreen } from "./ExpensesScreen";
import { MovementsScreen } from "./MovementsScreen";
import { t } from "../i18n";

/** Cash & Expenses: where the business's money is and where it went. */
export function MoneyModule({ tab, ...props }: ScreenProps & { tab?: string | undefined }) {
  const { can } = props.access;
  const counts = ["cash.view", "cash.open", "cash.close", "cash.reconcile", "cash.adjust.approve"].some(can);
  const tabs = [
    ...(can("cash.view") || can("cash.account.manage") ? [{ id: "accounts", label: t("Accounts") }] : []),
    ...(can("expense.view") || can("expense.create") ? [{ id: "expenses", label: t("Expenses") }] : []),
    ...(counts ? [{ id: "counts", label: t("Shifts & counts") }] : []),
    ...(can("cash.view") ? [{ id: "movements", label: t("All movements") }] : []),
  ];
  const [chosen, setChosen] = useState(tab === "add-expense" ? "expenses" : tab ?? "accounts");
  const current = tabs.some((item) => item.id === chosen) ? chosen : tabs[0]?.id ?? "";
  return <div className="module">
    <ModuleTabs label={t("Cash and expenses")} tabs={tabs} current={current} onSelect={setChosen} />
    {current === "accounts" && <AccountsScreen {...props} />}
    {current === "expenses" && <ExpensesScreen {...props} adding={tab === "add-expense"} />}
    {current === "counts" && <CountsScreen {...props} />}
    {current === "movements" && <MovementsScreen {...props} />}
  </div>;
}
