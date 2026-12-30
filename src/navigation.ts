/** The pages in the owner's approved layout, in sidebar order, with Purchasing and
 *  Cash & Expenses beside the pages they belong with. See docs/product/APP_LAYOUT.md. */
import { t } from "./i18n";
export const pages = [
  { id: "dashboard", name: t("Dashboard"), needs: [] },
  { id: "sales", name: t("Sales & Products"), needs: ["sale.view", "sale.create", "sale.post", "product.view", "price.view"] },
  { id: "inventory", name: t("Inventory"), needs: ["stock.view", "stock.receive", "stock.transfer", "stock.count", "stock.adjust.create", "stock.adjust.approve", "warehouse.view", "warehouse.manage"] },
  { id: "purchasing", name: t("Purchasing"), needs: ["supplier.view"] },
  { id: "customers", name: t("Customers"), needs: ["customer.view"] },
  { id: "money", name: t("Cash & Expenses"), needs: ["cash.view", "cash.open", "cash.close", "cash.reconcile", "cash.adjust.approve", "cash.account.manage", "expense.view", "expense.create", "expense.approve"] },
  { id: "employees", name: t("Employees"), needs: ["employee.view"] },
  { id: "roles", name: t("Roles & Permissions"), needs: ["role.view"] },
  { id: "audit", name: t("Audit History"), needs: ["audit.view"] },
  { id: "settings", name: t("Business Settings"), needs: [] },
  { id: "reports", name: t("Reports"), needs: ["sale.view", "supplier.view", "stock.view", "customer.view", "expense.view", "cash.view", "audit.view"] },
  { id: "help", name: t("Help & Support"), needs: [] },
] as const;

export type PageId = (typeof pages)[number]["id"];
/** Where to go: a page, and optionally one of its tabs and one of its records. */
export type Route = { page: PageId; tab?: string; id?: string };
