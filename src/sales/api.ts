/** Typed calls for sales, customers, payments and returns. See docs/architecture/SALES_CONTRACTS.md. */
import { invoke } from "@tauri-apps/api/core";

export type Method = "cash" | "bank" | "mobile_money";
export type Tender = { method: Method; reference: string | null; allowRepeatedReference: boolean; accountId?: string | null };
export type SaleLineInput = { productUnitId: string; quantity: string; unitPrice: string | null; discount: string | null };
export type SaleInput = { locationId: string; customerId: string | null; note: string | null; lines: SaleLineInput[] };
export type DraftRef = { id: string; version: number };
export type PaymentPart = { amount: string; tender: Tender };
export type PostSaleInput = { draft: DraftRef | null; sale: SaleInput | null; expectedTotal: string; useCredit: string | null; payment: PaymentPart | null };
export type QuoteLine = { productUnitId: string; sku: string; productName: string; unitName: string; quantity: string; listPrice: string | null; unitPrice: string; discount: string; total: string; isOverride: boolean; available: string; baseUnit: string; enoughStock: boolean };
export type Quote = { currency: string; subtotal: string; discount: string; total: string; lines: QuoteLine[] };

export type Payment = {
  id: string; number: string; direction: "in" | "out"; method: Method; reference: string; note: string; amount: string; currency: string;
  branchId: string; branchName: string; customerId: string | null; customerName: string | null; saleReturnId: string | null; businessDate: string; createdByName: string;
  isReversed: boolean; reversalReason: string | null; reversedByName: string | null; allocations: { kind: "sale" | "opening"; saleId: string; saleNumber: string; amount: string }[]; canReverse: boolean;
};
export type SaleSummary = {
  id: string; number: string | null; status: "draft" | "posted" | "discarded"; version: number; branchId: string; branchName: string; locationId: string; locationName: string;
  customerId: string | null; customerName: string | null; businessDate: string; createdByName: string; postedByName: string | null; currency: string;
  total: string; returned: string; outstanding: string; paymentState: "unpaid" | "part_paid" | "paid" | null; returnState: "none" | "partial" | "full";
};
export type SaleLine = {
  id: string; productId: string; productUnitId: string; sku: string; productName: string; unitName: string; quantity: string; listPrice: string | null; unitPrice: string;
  discount: string; total: string; isOverride: boolean; overrideByName: string | null; baseUnit: string; baseQuantity: string; returned: string; returnable: string; returnableInUnit: string | null;
};
export type Sale = SaleSummary & {
  note: string; postedAt: string | null; subtotal: string; discount: string; lines: SaleLine[]; payments: Payment[];
  returns: { id: string; number: string; businessDate: string; total: string; reason: string }[];
  canEdit: boolean; canPost: boolean; canReceivePayment: boolean; canReturn: boolean;
};
export type SaleFilter = { search?: string; status?: string; customerId?: string; unpaidOnly?: boolean; dateFrom?: string; dateTo?: string; limit?: number; offset?: number };

export type Customer = { id: string; name: string; phone: string; note: string; isActive: boolean; version: number; creditAllowed: boolean; creditLimit: string | null; owed: string; credit: string; balance: string };
export type CustomerInput = { name: string; phone: string | null; note: string | null };
export type StatementEntry = { kind: "opening" | "opening_reversal" | "sale" | "payment" | "payment_reversal" | "return" | "refund"; sourceId: string; number: string; businessDate: string; branchName: string; change: string; balance: string };
/** What a customer owed before the business used this program. */
export type Opening = { id: string; number: string; branchId: string; branchName: string; owedSince: string; amount: string; outstanding: string; note: string; createdByName: string; removedReason: string | null; canRemove: boolean };
export type OpeningInput = { customerId: string; branchId: string; amount: string; owedSince: string; note: string | null };
export type Statement = { customer: Customer; currency: string; dateFrom: string | null; dateTo: string | null; openingBalance: string; closingBalance: string; entries: StatementEntry[] };
export type PaymentInput = { customerId: string; branchId: string; amount: string; tender: Tender; note: string | null; allocations: { saleId: string; amount: string }[] | null };
export type ReturnInput = { saleId: string; reason: string; refund: Tender | null; lines: { saleLineId: string; quantity: string; inBaseUnits: boolean; disposition: "restock" | "damaged"; note: string | null }[] };
export type ReturnPreview = { currency: string; total: string; reducesDebt: string; refundable: string; mustRefund: boolean };
export type SaleReturn = { id: string; number: string; total: string; refund: Payment | null };

export const quoteSale = (input: SaleInput, draftId: string | null) => invoke<Quote>("quote_sale", { input, draftId });
export const saveSaleDraft = (requestId: string, draft: DraftRef | null, input: SaleInput) => invoke<Sale>("save_sale_draft", { requestId, draft, input });
export const discardSaleDraft = (draft: DraftRef) => invoke<Sale>("discard_sale_draft", { draft });
export const postSale = (requestId: string, input: PostSaleInput) => invoke<Sale>("post_sale", { requestId, input });
export const listSales = (filter: SaleFilter) => invoke<{ items: SaleSummary[]; hasMore: boolean }>("list_sales", { filter });
export const getSale = (id: string) => invoke<Sale>("get_sale", { id });

export const listCustomers = (filter: { search?: string; status?: string; owingOnly?: boolean; limit?: number; offset?: number }) => invoke<{ items: Customer[]; hasMore: boolean }>("list_customers", { filter });
export const getCustomer = (id: string) => invoke<Customer>("get_customer", { id });
export const createCustomer = (input: CustomerInput) => invoke<Customer>("create_customer", { input });
export const updateCustomer = (id: string, version: number, input: CustomerInput) => invoke<Customer>("update_customer", { id, version, input });
export const setCustomerActive = (id: string, version: number, active: boolean) => invoke<Customer>("set_customer_active", { id, version, active });
export const configureCustomerCredit = (id: string, version: number, allowed: boolean, limit: string | null) => invoke<Customer>("configure_customer_credit", { id, version, allowed, limit });
export const customerStatement = (id: string, dateFrom: string | null, dateTo: string | null) => invoke<Statement>("customer_statement", { id, dateFrom, dateTo });

export const customerOpenings = (customerId: string) => invoke<Opening[]>("customer_openings", { customerId });
export const recordCustomerOpening = (requestId: string, input: OpeningInput) => invoke<Opening>("record_customer_opening", { requestId, input });
export const removeCustomerOpening = (id: string, reason: string) => invoke<Opening>("remove_customer_opening", { id, reason });

export const recordPayment = (requestId: string, input: PaymentInput) => invoke<Payment>("record_payment", { requestId, input });
export const reversePayment = (id: string, reason: string) => invoke<Payment>("reverse_payment", { id, reason });
export const applyCustomerCredit = (requestId: string, saleId: string, amount: string) => invoke<string>("apply_customer_credit", { requestId, input: { saleId, amount } });
export const refundCustomerCredit = (requestId: string, input: { customerId: string; branchId: string; amount: string; tender: Tender; reason: string }) => invoke<Payment>("refund_customer_credit", { requestId, input });
export const previewReturn = (input: ReturnInput) => invoke<ReturnPreview>("preview_return", { input });
export const postReturn = (requestId: string, input: ReturnInput) => invoke<SaleReturn>("post_return", { requestId, input });
