/** The seven approved modules, in the owner's order (PRD section 6). */
export const modules = [
  { id: "dashboard", name: "Dashboard", areas: "Business overview, daily activity and operational alerts." },
  { id: "administration", name: "Business Administration", areas: "Business setup, branches, employees and roles, devices, synchronization, backups, licensing and application settings." },
  { id: "inventory", name: "Products & Inventory", areas: "Product catalogue, units, prices, stock ledger, counts, adjustments and warehouses." },
  { id: "sales", name: "Sales & Customers", areas: "Sales workspace, new sale, sales history, customer accounts, credit, payments, returns and refunds." },
  { id: "purchasing", name: "Purchasing & Suppliers", areas: "Supplier directory, purchase orders, goods receiving and supplier balances." },
  { id: "cash", name: "Cash & Expenses", areas: "Payment records, cash registers, closing and reconciliation, and expenses." },
  { id: "reports", name: "Reports & Audit", areas: "Operational reports, exports and audit history." },
] as const;

export type ModuleId = (typeof modules)[number]["id"];
