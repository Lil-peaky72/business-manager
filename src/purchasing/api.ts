/** Typed calls for suppliers and purchasing. See docs/architecture/PURCHASING_AND_MONEY_CONTRACTS.md. */
import { invoke } from "@tauri-apps/api/core";
import type { Tender } from "../sales/api";

export type Page<T> = { items: T[]; hasMore: boolean };
export type RecordRef = { id: string; version: number };
export type Filter = { search?: string; supplierId?: string; branchId?: string; status?: string; dateFrom?: string; dateTo?: string; limit?: number; offset?: number };

export type Contact = { id: string; name: string; position: string; phone: string; email: string; isActive: boolean; version: number };
export type Supplier = {
  id: string; name: string; phone: string; email: string; address: string; taxNumber: string; paymentDetails: string; paymentTermsDays: number | null; note: string;
  isActive: boolean; version: number; owed: string; credit: string; balance: string; contacts: Contact[];
};
export type SupplierInput = { name: string; phone: string | null; email: string | null; address: string | null; taxNumber: string | null; paymentDetails: string | null; paymentTermsDays: number | null; note: string | null };
export type ContactInput = { name: string; position: string | null; phone: string | null; email: string | null; isActive: boolean | null };
export type SupplierStatement = {
  supplier: Supplier; currency: string; dateFrom: string | null; dateTo: string | null; openingBalance: string; closingBalance: string;
  entries: { kind: string; sourceId: string; number: string; supplierReference: string; businessDate: string; branchName: string; change: string; balance: string }[];
};

export type OrderLine = {
  id: string; productId: string; productUnitId: string; sku: string; productName: string; unitName: string; quantity: string; baseUnit: string; ordered: string;
  received: string; damaged: string; remaining: string; remainingInUnit: string | null; unitCost: string | null; total: string | null;
};
export type Order = {
  id: string; number: string; status: "draft" | "approved" | "closed" | "cancelled"; receivedState: "none" | "partial" | "complete"; version: number; supplierId: string; supplierName: string;
  branchId: string; branchName: string; locationId: string; locationName: string; expectedDate: string | null; note: string; currency: string; total: string | null; businessDate: string;
  createdByName: string; approvedByName: string | null; endedByName: string | null; endReason: string | null; lines: OrderLine[];
  canEdit: boolean; canApprove: boolean; canReceive: boolean; canClose: boolean; canCancel: boolean;
};
export type OrderInput = { supplierId: string; locationId: string; expectedDate: string | null; note: string | null; lines: { productUnitId: string; quantity: string; unitCost: string }[] };

export type ReceiptLine = {
  id: string; orderLineId: string | null; productId: string; sku: string; productName: string; unitName: string; quantity: string; baseUnit: string; accepted: string; damaged: string;
  invoiced: string; returned: string; toInvoice: string; returnable: string; unitCost: string | null; differenceNote: string;
};
export type Receipt = {
  id: string; number: string; supplierId: string; supplierName: string; orderId: string | null; orderNumber: string | null; branchId: string; branchName: string; locationId: string; locationName: string;
  supplierReference: string; note: string; businessDate: string; createdByName: string; isReversed: boolean; reversalReason: string | null; reversedByName: string | null; lines: ReceiptLine[]; canReverse: boolean; canReturn: boolean;
};
export type ReceiptInput = {
  orderId: string | null; supplierId: string | null; locationId: string | null; supplierReference: string | null; note: string | null;
  lines: { orderLineId: string | null; productUnitId: string | null; quantity: string; damaged: string | null; unitCost: string | null; differenceNote: string | null }[];
};

export type Invoice = {
  id: string; number: string; supplierId: string; supplierName: string; branchId: string; branchName: string; supplierReference: string; invoiceDate: string; dueDate: string | null; isOverdue: boolean;
  note: string; currency: string; total: string; outstanding: string; isOpening: boolean; paymentState: "unpaid" | "part_paid" | "paid" | "reversed"; businessDate: string; createdByName: string; reversalReason: string | null; reversedByName: string | null;
  lines: { receiptLineId: string | null; receiptNumber: string | null; sku: string | null; description: string; quantity: string | null; baseUnit: string | null; amount: string; expectedAmount: string | null }[];
  canPay: boolean; canReverse: boolean;
};
export type InvoiceInput = {
  supplierId: string; branchId: string; supplierReference: string | null; invoiceDate: string; dueDate: string | null; note: string | null; total: string; allowRepeatedReference: boolean;
  lines: { receiptLineId: string | null; quantity: string | null; inBaseUnits: boolean; description: string | null; amount: string }[];
};
export type SupplierPayment = {
  id: string; number: string; direction: "in" | "out"; method: string; reference: string; note: string; amount: string; currency: string; supplierId: string; supplierName: string; branchId: string; branchName: string;
  businessDate: string; createdByName: string; isReversed: boolean; reversalReason: string | null; reversedByName: string | null; allocations: { invoiceId: string; invoiceNumber: string; amount: string }[]; canReverse: boolean;
};
export type SupplierPaymentInput = { supplierId: string; branchId: string; amount: string; tender: Tender; note: string | null; allocations: { invoiceId: string; amount: string }[] | null };
export type SupplierCredit = { id: string; number: string; supplierId: string; supplierName: string; branchId: string; branchName: string; supplierReference: string; reason: string; currency: string; amount: string; available: string; returnNumber: string | null; businessDate: string; createdByName: string };
export type SupplierReturn = { id: string; number: string; supplierId: string; supplierName: string; receiptId: string; receiptNumber: string; reason: string; businessDate: string; createdByName: string; currency: string; creditTotal: string; creditNumber: string | null; lines: { receiptLineId: string; sku: string; productName: string; quantity: string; baseUnit: string; notInvoiced: string; credit: string }[] };

export const listSuppliers = (filter: { search?: string; status?: string; owingOnly?: boolean; limit?: number; offset?: number }) => invoke<Page<Supplier>>("list_suppliers", { filter });
export const getSupplier = (id: string) => invoke<Supplier>("get_supplier", { id });
export const createSupplier = (input: SupplierInput) => invoke<Supplier>("create_supplier", { input });
export const updateSupplier = (id: string, version: number, input: SupplierInput) => invoke<Supplier>("update_supplier", { id, version, input });
export const setSupplierActive = (id: string, version: number, active: boolean) => invoke<Supplier>("set_supplier_active", { id, version, active });
export const saveSupplierContact = (supplierId: string, contact: RecordRef | null, input: ContactInput) => invoke<Supplier>("save_supplier_contact", { supplierId, contact, input });
export const supplierStatement = (id: string, dateFrom: string | null, dateTo: string | null) => invoke<SupplierStatement>("supplier_statement", { id, dateFrom, dateTo });

export const listOrders = (filter: Filter) => invoke<Page<Order>>("list_purchase_orders", { filter });
export const getOrder = (id: string) => invoke<Order>("get_purchase_order", { id });
export const saveOrder = (requestId: string, draft: RecordRef | null, input: OrderInput) => invoke<Order>("save_purchase_order", { requestId, draft, input });
export const approveOrder = (order: RecordRef) => invoke<Order>("approve_purchase_order", { order });
export const endOrder = (order: RecordRef, reason: string) => invoke<Order>("end_purchase_order", { order, reason });

export const listReceipts = (filter: Filter) => invoke<Page<Receipt>>("list_goods_receipts", { filter });
export const getReceipt = (id: string) => invoke<Receipt>("get_goods_receipt", { id });
export const receiveGoods = (requestId: string, input: ReceiptInput) => invoke<Receipt>("receive_goods", { requestId, input });
export const reverseReceipt = (id: string, reason: string) => invoke<Receipt>("reverse_goods_receipt", { id, reason });
export const returnToSupplier = (requestId: string, input: { receiptId: string; reason: string; lines: { receiptLineId: string; quantity: string; inBaseUnits: boolean }[] }) => invoke<SupplierReturn>("return_to_supplier", { requestId, input });

export const listInvoices = (filter: Filter) => invoke<Page<Invoice>>("list_supplier_invoices", { filter });
export const getInvoice = (id: string) => invoke<Invoice>("get_supplier_invoice", { id });
export const recordInvoice = (requestId: string, input: InvoiceInput) => invoke<Invoice>("record_supplier_invoice", { requestId, input });
export type SupplierOpeningInput = { supplierId: string; branchId: string; amount: string; owedSince: string; dueDate: string | null; note: string | null };
export const recordSupplierOpening = (requestId: string, input: SupplierOpeningInput) => invoke<Invoice>("record_supplier_opening", { requestId, input });
export const reverseInvoice = (id: string, reason: string) => invoke<Invoice>("reverse_supplier_invoice", { id, reason });

export const listSupplierPayments = (filter: Filter) => invoke<Page<SupplierPayment>>("list_supplier_payments", { filter });
export const paySupplier = (requestId: string, input: SupplierPaymentInput) => invoke<SupplierPayment>("pay_supplier", { requestId, input });
export const reverseSupplierPayment = (id: string, reason: string) => invoke<SupplierPayment>("reverse_supplier_payment", { id, reason });
export const listSupplierCredits = (filter: Filter) => invoke<Page<SupplierCredit>>("list_supplier_credits", { filter });
export const recordSupplierCredit = (requestId: string, input: { supplierId: string; branchId: string; amount: string; supplierReference: string | null; reason: string }) => invoke<SupplierCredit>("record_supplier_credit", { requestId, input });
export const applySupplierCredit = (requestId: string, invoiceId: string, amount: string) => invoke<Invoice>("apply_supplier_credit", { requestId, input: { invoiceId, amount } });
export const receiveSupplierRefund = (requestId: string, input: { supplierId: string; branchId: string; amount: string; tender: Tender; reason: string }) => invoke<SupplierPayment>("receive_supplier_refund", { requestId, input });
export const listSupplierReturns = (filter: Filter) => invoke<Page<SupplierReturn>>("list_supplier_returns", { filter });
