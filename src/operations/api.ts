/** Typed calls for the dashboard, catalogue, pricing, locations, stock and audit search.
 *  Quantities and money cross as exact text; Rust owns all arithmetic. */
import { invoke } from "@tauri-apps/api/core";

/** `inCharge`: the owner, or the manager of the branch on the branch's own computer. */
export type MyPermissions = { isOwner: boolean; inCharge: boolean; any: string[]; businessWide: string[]; currency: string; today: string; roles: string[] };

export type Category = { id: string; name: string; parentId: string | null; isActive: boolean; version: number; path: string; depth: number; productCount: number };
export type CategoryInput = { name: string; parentId: string | null };
export type Unit = { id: string; name: string; symbol: string };
export type UnitInput = { name: string; symbol: string };
export type Product = {
  id: string; sku: string; name: string; description: string; categoryId: string | null; categoryName: string | null;
  baseUnitId: string; baseUnitName: string; baseUnitSymbol: string; qtyScale: number; isActive: boolean; version: number; reorderLevel: string | null;
};
export type ProductUnit = { id: string; unitId: string; unitName: string; symbol: string; factorNum: number; factorDen: number; forSale: boolean; forPurchase: boolean; isBase: boolean; barcode: string | null };
export type ProductDetail = Product & { baseLocked: boolean; units: ProductUnit[] };
export type ProductPage = { items: Product[]; hasMore: boolean };
export type ProductFilter = { search: string; categoryId: string; status: string };
export type ProductInput = { sku: string; name: string; description: string | null; categoryId: string | null; baseUnitId: string; qtyScale: number; reorderLevel: string | null; barcode?: string | null };
export type ProductUnitInput = { unitId: string; factorNum: number; factorDen: number; forSale: boolean; forPurchase: boolean; barcode?: string | null };
export type ProductOption = { id: string; sku: string; name: string; isActive: boolean; baseUnitSymbol: string; qtyScale: number; units: ProductUnit[] };

export type Price = {
  id: string; productUnitId: string; unitName: string; isDefault: boolean; minQuantity: string; unitPrice: string; currency: string;
  validFrom: string; validTo: string | null; state: "current" | "scheduled" | "ended" | "cancelled" | "retired_unit";
  createdByName: string; createdAt: string; cancelReason: string | null;
};
export type PriceInput = { productUnitId: string; minQuantity: string | null; unitPrice: string; validFrom: string; validTo: string | null };
export type AppliedPrice = { priceId: string; unitPrice: string; currency: string; unitName: string; minQuantity: string; isDefault: boolean; date: string };

export type Branch = { id: string; code: string; name: string; isActive: boolean };
export type Location = { id: string; branchId: string; branchName: string; kind: "warehouse" | "shopfloor"; name: string; address: string; notes: string; isActive: boolean; version: number; stockedProducts: number };
export type LocationInput = { branchId: string; kind: string; name: string; address: string | null; notes: string | null };

export type Balance = { productId: string; sku: string; productName: string; productActive: boolean; locationId: string | null; locationName: string | null; branchName: string | null; onHand: string; unit: string; equivalent: string | null };
export type BalancePage = { items: Balance[]; hasMore: boolean };
export type LowStock = { productId: string; sku: string; productName: string; unit: string; onHand: string; reorderLevel: string; onOrder: string };
export type Position = { asOf: number; items: { productId: string; onHand: string }[] };
export type Movement = { id: string; localTime: string; movementType: string; locationName: string; sku: string; productName: string; quantity: string; unit: string; sourceNumber: string; actorName: string; isReversed: boolean };
export type MovementPage = { items: Movement[]; hasMore: boolean };
export type DocumentType = "opening" | "receipt" | "adjustment" | "count";
export type LineInput = { productUnitId: string; quantity: string; unitCost: string | null; direction: "increase" | "decrease" | null };
export type DocumentInput = { docType: DocumentType; locationId: string; supplierName: string | null; reference: string | null; reason: string | null; lines: LineInput[]; postNow: boolean; countedAsOf: number | null };
export type StockDocument = {
  id: string; number: string; docType: DocumentType; status: "pending" | "posted" | "rejected" | "reversed"; locationId: string; locationName: string;
  supplierName: string; reference: string; reason: string; businessDate: string; createdByName: string; decidedByName: string | null;
  decisionNote: string | null; reversedByName: string | null; reversalReason: string | null; lineCount: number;
  lines: { sku: string; productName: string; unitName: string; enteredQuantity: string; quantity: string; baseUnit: string; expected: string | null; counted: string | null; unitCost: string | null }[];
  canApprove: boolean; canReject: boolean; canReverse: boolean;
};
export type TransferLine = { id: string; sku: string; productName: string; unitName: string; baseUnit: string; enteredQuantity: string; quantity: string; received: string; damaged: string; short: string; outstanding: string; outstandingInUnit: string | null; discrepancyReasons: string[] };
export type Transfer = { id: string; number: string; status: "in_transit" | "completed" | "cancelled"; fromLocationName: string; toLocationName: string; reason: string; reference: string; businessDate: string; createdByName: string; cancelReason: string | null; hasDiscrepancy: boolean; lines: TransferLine[]; canReceive: boolean; canCancel: boolean };
export type TransferInput = { fromLocationId: string; toLocationId: string; reason: string | null; reference: string | null; lines: { productUnitId: string; quantity: string }[]; receiveNow: boolean };
export type ReceiptInput = { transferId: string; note: string | null; lines: { transferLineId: string; received: string | null; damaged: string | null; short: string | null; reason: string | null; inBaseUnits: boolean }[] };

export type AuditFilter = { search?: string; category?: string; actorUserId?: string; dateFrom?: string; dateTo?: string; limit?: number; offset?: number };
export type AuditEvent = { id: string; occurredAt: string; localTime: string; action: string; category: string; actorUserId: string | null; actorName: string; entityType: string; entityId: string | null; entityLabel: string; branchName: string | null; reason: string | null; before: unknown; after: unknown; hashHex: string };
export type AuditPage = { events: AuditEvent[]; hasMore: boolean };
export type AuditActor = { userId: string; name: string };

/** One per open form: the backend posts a repeated request only once. */
export function newRequestId(): string {
  return [...crypto.getRandomValues(new Uint8Array(16))].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

export const myPermissions = () => invoke<MyPermissions>("my_permissions");

export const listCategories = () => invoke<Category[]>("list_categories");
export const createCategory = (input: CategoryInput) => invoke<Category>("create_category", { input });
export const updateCategory = (id: string, version: number, input: CategoryInput) => invoke<Category>("update_category", { id, version, input });
export const setCategoryActive = (id: string, version: number, active: boolean) => invoke<Category>("set_category_active", { id, version, active });
export const listUnits = () => invoke<Unit[]>("list_units");
export const createUnit = (input: UnitInput) => invoke<Unit>("create_unit", { input });
export const updateUnit = (id: string, input: UnitInput) => invoke<Unit>("update_unit", { id, input });

export const listProducts = (filter: ProductFilter) => invoke<ProductPage>("list_products", { filter });
export const productOptions = () => invoke<ProductOption[]>("product_options");
export const getProduct = (id: string) => invoke<ProductDetail>("get_product", { id });
export const createProduct = (input: ProductInput) => invoke<ProductDetail>("create_product", { input });
export const updateProduct = (id: string, version: number, input: ProductInput) => invoke<ProductDetail>("update_product", { id, version, input });
export const setProductActive = (id: string, version: number, active: boolean) => invoke<ProductDetail>("set_product_active", { id, version, active });
export const addProductUnit = (productId: string, input: ProductUnitInput) => invoke<ProductDetail>("add_product_unit", { productId, input });
export const setProductUnitUse = (id: string, forSale: boolean, forPurchase: boolean) => invoke<ProductDetail>("set_product_unit_use", { id, forSale, forPurchase });
export const setProductBarcode = (id: string, barcode: string | null) => invoke<ProductDetail>("set_product_barcode", { id, barcode });
export const retireProductUnit = (id: string) => invoke<ProductDetail>("retire_product_unit", { id });

export const listPrices = (productId: string) => invoke<Price[]>("list_prices", { productId });
export const setPrice = (requestId: string, input: PriceInput) => invoke<Price>("set_price", { requestId, input });
export const removePrice = (id: string, reason: string) => invoke<Price>("remove_price", { id, reason });
export const applicablePrice = (productUnitId: string, quantity: string, date: string | null) => invoke<AppliedPrice | null>("applicable_price", { productUnitId, quantity, date });

export const listBranches = () => invoke<Branch[]>("list_branches");
export const createBranch = (code: string, name: string) => invoke<Branch>("create_branch", { code, name });
export const listLocations = () => invoke<Location[]>("list_locations");
export const createLocation = (input: LocationInput) => invoke<Location>("create_location", { input });
export const updateLocation = (id: string, version: number, input: LocationInput) => invoke<Location>("update_location", { id, version, input });
export const setLocationActive = (id: string, version: number, active: boolean) => invoke<Location>("set_location_active", { id, version, active });

export const listBalances = (filter: { locationId?: string; search?: string; byProduct?: boolean }) => invoke<BalancePage>("list_balances", { filter });
export const lowStock = () => invoke<LowStock[]>("low_stock");
export const stockPosition = (locationId: string) => invoke<Position>("stock_position", { locationId });
export const listMovements = (filter: { locationId?: string; productId?: string; limit?: number; offset?: number }) => invoke<MovementPage>("list_movements", { filter });
export const listStockDocuments = (filter: { status?: string; locationId?: string }) => invoke<StockDocument[]>("list_stock_documents", { filter });
export const getStockDocument = (id: string) => invoke<StockDocument>("get_stock_document", { id });
export const createStockDocument = (requestId: string, input: DocumentInput) => invoke<StockDocument>("create_stock_document", { requestId, input });
export const approveStockDocument = (id: string, note: string | null) => invoke<StockDocument>("approve_stock_document", { id, note });
export const rejectStockDocument = (id: string, note: string) => invoke<StockDocument>("reject_stock_document", { id, note });
export const reverseStockDocument = (id: string, reason: string) => invoke<StockDocument>("reverse_stock_document", { id, reason });
export const listTransfers = () => invoke<Transfer[]>("list_transfers");
export const dispatchTransfer = (requestId: string, input: TransferInput) => invoke<Transfer>("dispatch_transfer", { requestId, input });
export const receiveTransfer = (requestId: string, input: ReceiptInput) => invoke<Transfer>("receive_transfer", { requestId, input });
export const cancelTransfer = (id: string, reason: string) => invoke<Transfer>("cancel_transfer", { id, reason });

export const searchAudit = (filter: AuditFilter) => invoke<AuditPage>("search_audit", { filter });
export const auditActors = () => invoke<AuditActor[]>("audit_actors");

export type BusinessDetails = { name: string; currency: string; timeZone: string; locale: string; taxNumber: string; address: string; phone: string; email: string; isActive: boolean; costingMethod: CostingMethod };
export type CostingMethod = "moving_average" | "fifo";
export type BusinessDetailsInput = { name: string; timeZone: string; locale: string; taxNumber: string | null; address: string | null; phone: string | null; email: string | null };
export type Figure = { value: string; changePercent: string | null; trend: number[] };
export type DashboardData = { today: string; currency: string; salesThisMonth: Figure | null; productsInStock: Figure | null; team: Figure | null; roles: { role: string; count: number }[]; staffRoles: number; staffRolesWithPermissions: number };
export type Health = { percent: string; checks: { code: string; ok: boolean }[]; checkedAt: string };
export type Alert = { kind: string; count: number };
export type Hit = { kind: "product" | "customer" | "sale" | "employee" | "supplier"; id: string; title: string; detail: string };
export type SalesReport = {
  dateFrom: string; dateTo: string; currency: string; generatedAt: string; sales: number; sold: string; discounts: string; returned: string; net: string;
  received: string; refunded: string; stillOwed: string;
  days: { date: string; sales: number; sold: string; returned: string; net: string; netMinor: number }[];
  products: { sku: string; productName: string; net: string }[]; methods: { method: string; received: string; refunded: string }[];
};
export const businessDetails = () => invoke<BusinessDetails>("business_details");
export const updateBusinessDetails = (input: BusinessDetailsInput) => invoke<BusinessDetails>("update_business_details", { input });
export const loadDashboard = () => invoke<DashboardData>("dashboard");
/** The last daily check, or a new one with `again`. */
export const systemHealth = (again = false) => invoke<Health>("system_health", { again });
export type Notice = { id: string; text: string; audience: "business" | "branch" | "employee"; audienceName: string | null; forMe: boolean; postedBy: string; postedAt: string; shownUntil: string | null; mayRemove: boolean };
/** Whom this person may write to. */
export type Audiences = { wholeBusiness: boolean; branches: { id: string; name: string }[]; employees: { id: string; name: string }[] };
export const listNotices = () => invoke<Notice[]>("list_notices");
export const noticeAudiences = () => invoke<Audiences>("notice_audiences");
export const postNotice = (requestId: string, input: { text: string; branchId: string | null; employeeId: string | null; shownUntil: string | null }) => invoke<Notice[]>("post_notice", { requestId, input });
export const removeNotice = (id: string) => invoke<Notice[]>("remove_notice", { id });
export const listAlerts = () => invoke<Alert[]>("list_alerts");
export const searchEverything = (query: string) => invoke<Hit[]>("search_everything", { query });
export const salesReport = (dateFrom: string, dateTo: string) => invoke<SalesReport>("sales_report", { dateFrom, dateTo });
