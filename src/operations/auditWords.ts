/** What each recorded action is called, in the dashboard and the audit history. */
import { t, word } from "../i18n";
const titles: Record<string, string> = {
  "access.denied": t("Refused attempt"),
  "backup.created": t("Backup made"), "backup.records_exported": t("All records downloaded"), "backup.restored": t("Backup restored"), "backup.settings_changed": t("Backup settings changed"),
  "branch.created": t("New branch added"), "business.updated": t("Business profile updated"), "business.costing_changed": t("Stock cost method changed"),
  "cash.account_activated": t("Money account reactivated"), "cash.account_created": t("Money account added"), "cash.account_deactivated": t("Money account deactivated"), "cash.account_updated": t("Money account changed"),
  "cash.contribution_posted": t("Owner put money in"), "cash.contribution_reversed": t("Owner's money in reversed"), "cash.drawing_posted": t("Owner took money out"), "cash.drawing_reversed": t("Owner's money out reversed"),
  "cash.opening_posted": t("Opening balance recorded"), "cash.opening_reversed": t("Opening balance reversed"), "cash.transfer_posted": t("Money moved between accounts"), "cash.transfer_reversed": t("Money transfer reversed"),
  "cash.difference_accepted": t("Cash difference accepted"), "cash.difference_rejected": t("Cash difference not accepted"), "cash.reconciled": t("Account checked"), "cash.shift_closed": t("Shift closed"), "cash.shift_opened": t("Shift opened"),
  "category.created": t("New category added"), "category.deactivated": t("Category deactivated"), "category.reactivated": t("Category reactivated"), "category.updated": t("Category changed"),
  "customer.activated": t("Customer reactivated"), "customer.created": t("New customer added"), "customer.credit_changed": t("Credit terms changed"), "customer.deactivated": t("Customer deactivated"), "customer.updated": t("Customer details updated"),
  "employee.created": t("New employee added"), "employee.deactivated": t("Employee deactivated"), "employee.password_changed": t("Password changed"), "employee.reactivated": t("Employee reactivated"), "employee.sign_in_added": t("Sign-in given"), "employee.sign_in_changed": t("Sign-in changed"), "employee.updated": t("Employee details updated"),
  "customer.opening_recorded": t("Opening debt recorded"), "customer.opening_removed": t("Opening debt removed"), "import.completed": t("List imported from a file"), "supplier.opening_recorded": t("Opening debt to supplier recorded"),
  "expense.category_saved": t("Kind of expense saved"), "expense.categories_started": t("Usual kinds of expense added"), "expense.posted": t("Expense paid"), "expense.rejected": t("Expense rejected"), "expense.requested": t("Expense waiting for approval"), "expense.reversed": t("Expense reversed"),
  "goods_receipt.posted": t("Goods received"), "goods_receipt.reversed": t("Delivery reversed"), "licence.imported": t("Licence saved"), "licence.received": t("Licence received from the vendor"),
  "location.activated": t("Location reactivated"), "location.created": t("New location added"), "location.deactivated": t("Location deactivated"), "location.updated": t("Location changed"),
  "notice.posted": t("Notice posted"), "notice.removed": t("Notice taken down"),
  "payment.credit_applied": t("Customer credit used"), "payment.received": t("Payment received"), "payment.refunded": t("Refund paid"), "payment.reversed": t("Payment reversed"),
  "price.cancelled": t("Price cancelled"), "price.created": t("New price set"), "price.ended": t("Price ended"), "price.superseded": t("Price replaced"),
  "product.activated": t("Product reactivated"), "product.created": t("New product added"), "product.deactivated": t("Product deactivated"), "product.updated": t("Product details updated"), "product_unit.added": t("Unit added to a product"), "product_unit.retired": t("Unit taken from a product"), "product_unit.updated": t("Unit of a product changed"),
  "purchase.approved": t("Purchase order approved"), "purchase.cancelled": t("Purchase order cancelled"), "purchase.closed": t("Purchase order closed"), "purchase.draft_created": t("Purchase order drafted"), "purchase.draft_updated": t("Purchase order changed"),
  "recovery.code_confirmed": t("Recovery code set up"), "recovery.code_created": t("Recovery code made"), "recovery.key_change_started": t("Database key changed"), "recovery.password_reset": t("Owner's password reset with the recovery code"),
  "report.exported": t("Report saved"), "return.posted": t("Return recorded"),
  "role.assigned": t("Role given"), "role.created": t("New role created"), "role.permissions_changed": t("Permissions updated for"), "role.renamed": t("Role renamed"), "role.revoked": t("Role taken away"),
  "sale.draft_created": t("Sale drafted"), "sale.draft_discarded": t("Sale draft discarded"), "sale.draft_updated": t("Sale draft changed"), "sale.posted": t("Sale completed"),
  "stock.adjustment_posted": t("Stock adjusted"), "stock.adjustment_requested": t("Stock adjustment requested"), "stock.count_posted": t("Stock count posted"), "stock.count_submitted": t("Stock count sent for approval"), "stock.document_reversed": t("Stock entry reversed"), "stock.opening_posted": t("Opening stock recorded"), "stock.receipt_posted": t("Stock received"), "stock.request_rejected": t("Stock request rejected"),
  "supplier.activated": t("Supplier reactivated"), "supplier.contact_saved": t("Supplier contact saved"), "supplier.created": t("New supplier added"), "supplier.deactivated": t("Supplier deactivated"), "supplier.updated": t("Supplier details updated"),
  "supplier_credit.applied": t("Supplier credit used"), "supplier_credit.recorded": t("Supplier credit recorded"), "supplier_invoice.recorded": t("Supplier invoice recorded"), "supplier_invoice.reversed": t("Supplier invoice reversed"),
  "supplier_payment.recorded": t("Supplier paid"), "supplier_payment.refund_received": t("Money back from supplier"), "supplier_payment.reversed": t("Supplier payment reversed"), "supplier_return.posted": t("Goods returned to supplier"),
  "sync.computer_invited": t("Computer invited"), "sync.computer_revoked": t("Computer disconnected"), "sync.conflict_resolved": t("Conflict decided"), "sync.connected": t("Connected to the central service"), "sync.joined": t("Computer joined"), "sync.recovery_finished": t("Restored computer working again"),
  "transfer.cancelled": t("Transfer cancelled"), "transfer.dispatched": t("Transfer sent"), "transfer.received": t("Transfer received"), "unit.created": t("New unit added"), "unit.updated": t("Unit changed"),
};
/** An action without a title of its own still reads as words. */
export function actionText(action: string): string {
  const [subject = action, verb = ""] = action.split(".");
  const words = `${subject}: ${verb}`.replaceAll("_", " ");
  return titles[action] ?? words.charAt(0).toUpperCase() + words.slice(1);
}
/** The record of an event. Names that the business typed stay as they are. */
export function recordText(event: { action: string; entityLabel: string }): string {
  return event.action === "access.denied" || event.entityLabel === "Draft" ? word(event.entityLabel) : event.entityLabel;
}
