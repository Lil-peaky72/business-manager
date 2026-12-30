/** What each recorded action is called, in the dashboard and the audit history. */
const titles: Record<string, string> = {
  "access.denied": "Refused attempt",
  "backup.created": "Backup made", "backup.records_exported": "All records downloaded", "backup.restored": "Backup restored", "backup.settings_changed": "Backup settings changed",
  "branch.created": "New branch added", "business.updated": "Business profile updated", "business.costing_changed": "Stock cost method changed",
  "cash.account_activated": "Money account reactivated", "cash.account_created": "Money account added", "cash.account_deactivated": "Money account deactivated", "cash.account_updated": "Money account changed",
  "cash.difference_accepted": "Cash difference accepted", "cash.difference_rejected": "Cash difference not accepted", "cash.reconciled": "Account checked", "cash.shift_closed": "Shift closed", "cash.shift_opened": "Shift opened",
  "category.created": "New category added", "category.deactivated": "Category deactivated", "category.reactivated": "Category reactivated", "category.updated": "Category changed",
  "customer.activated": "Customer reactivated", "customer.created": "New customer added", "customer.credit_changed": "Credit terms changed", "customer.deactivated": "Customer deactivated", "customer.updated": "Customer details updated",
  "employee.created": "New employee added", "employee.deactivated": "Employee deactivated", "employee.password_changed": "Password changed", "employee.reactivated": "Employee reactivated", "employee.sign_in_added": "Sign-in given", "employee.sign_in_changed": "Sign-in changed", "employee.updated": "Employee details updated",
  "customer.opening_recorded": "Opening debt recorded", "customer.opening_removed": "Opening debt removed", "import.completed": "List imported from a file", "supplier.opening_recorded": "Opening debt to supplier recorded",
  "expense.category_saved": "Kind of expense saved", "expense.posted": "Expense paid", "expense.rejected": "Expense rejected", "expense.requested": "Expense waiting for approval",
  "goods_receipt.posted": "Goods received", "goods_receipt.reversed": "Delivery reversed", "licence.imported": "Licence saved", "licence.received": "Licence received from the vendor",
  "location.activated": "Location reactivated", "location.created": "New location added", "location.deactivated": "Location deactivated", "location.updated": "Location changed",
  "payment.credit_applied": "Customer credit used", "payment.received": "Payment received", "payment.refunded": "Refund paid", "payment.reversed": "Payment reversed",
  "price.cancelled": "Price cancelled", "price.created": "New price set", "price.ended": "Price ended", "price.superseded": "Price replaced",
  "product.activated": "Product reactivated", "product.created": "New product added", "product.deactivated": "Product deactivated", "product.updated": "Product details updated",
  "purchase.approved": "Purchase order approved", "purchase.cancelled": "Purchase order cancelled", "purchase.closed": "Purchase order closed", "purchase.draft_created": "Purchase order drafted", "purchase.draft_updated": "Purchase order changed",
  "recovery.code_confirmed": "Recovery code set up", "recovery.code_created": "Recovery code made", "recovery.key_change_started": "Database key changed", "recovery.password_reset": "Owner's password reset with the recovery code",
  "report.exported": "Report saved", "return.posted": "Return recorded",
  "role.assigned": "Role given", "role.created": "New role created", "role.permissions_changed": "Permissions updated for", "role.renamed": "Role renamed", "role.revoked": "Role taken away",
  "sale.draft_created": "Sale drafted", "sale.draft_discarded": "Sale draft discarded", "sale.draft_updated": "Sale draft changed", "sale.posted": "Sale completed",
  "stock.adjustment_posted": "Stock adjusted", "stock.adjustment_requested": "Stock adjustment requested", "stock.count_posted": "Stock count posted", "stock.count_submitted": "Stock count sent for approval", "stock.document_reversed": "Stock entry reversed", "stock.opening_posted": "Opening stock recorded", "stock.receipt_posted": "Stock received", "stock.request_rejected": "Stock request rejected",
  "supplier.activated": "Supplier reactivated", "supplier.contact_saved": "Supplier contact saved", "supplier.created": "New supplier added", "supplier.deactivated": "Supplier deactivated", "supplier.updated": "Supplier details updated",
  "supplier_credit.applied": "Supplier credit used", "supplier_credit.recorded": "Supplier credit recorded", "supplier_invoice.recorded": "Supplier invoice recorded", "supplier_invoice.reversed": "Supplier invoice reversed",
  "supplier_payment.recorded": "Supplier paid", "supplier_payment.refund_received": "Money back from supplier", "supplier_payment.reversed": "Supplier payment reversed", "supplier_return.posted": "Goods returned to supplier",
  "sync.computer_invited": "Computer invited", "sync.computer_revoked": "Computer disconnected", "sync.conflict_resolved": "Conflict decided", "sync.connected": "Connected to the central service", "sync.joined": "Computer joined", "sync.recovery_finished": "Restored computer working again",
  "transfer.cancelled": "Transfer cancelled", "transfer.dispatched": "Transfer sent", "transfer.received": "Transfer received", "unit.created": "New unit added", "unit.updated": "Unit changed",
};
/** An action without a title of its own still reads as words. */
export function actionText(action: string): string {
  const [subject = action, verb = ""] = action.split(".");
  const words = `${subject}: ${verb}`.replaceAll("_", " ");
  return titles[action] ?? words.charAt(0).toUpperCase() + words.slice(1);
}
