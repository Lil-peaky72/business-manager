//! Thin Tauri commands for catalogue, pricing, locations, stock, sales,
//! customers, payments, returns and audit search. Each one resolves the signed-in user from the Rust session and calls
//! a service; the webview cannot supply a business, user or device, and there is
//! no command that writes audit rows.

use std::sync::Arc;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_operations::audit::{self, AuditActor, AuditFilter, AuditPage};
use business_manager_operations::catalog::{
    self, Category, CategoryInput, ProductDetail, ProductFilter, ProductInput, ProductOption,
    ProductPage, ProductUnitInput, Unit, UnitInput,
};
use business_manager_operations::context::{self, MyPermissions};
use business_manager_operations::costing::Method;
use business_manager_operations::customers::{
    self, Customer, CustomerFilter, CustomerInput, CustomerPage, Opening, OpeningInput, Statement,
};
use business_manager_operations::insight::{self, Alert, Dashboard, Hit, SalesReport};
use business_manager_operations::locations::{self, Branch, Location, LocationInput};
use business_manager_operations::money::{
    self, Account, AccountInput, CashEntry, CashPosition, Count, CountInput, ExpenseCategory,
    MoneyFilter, MoneyRecord, RecordInput, Shift,
};
use business_manager_operations::notices::{self, Audiences, Notice, NoticeInput};
use business_manager_operations::payables::{
    self, CreditInput, Invoice, InvoiceInput, InvoiceShare, SupplierCredit, SupplierOpeningInput,
    SupplierPayment, SupplierPaymentInput, SupplierRefundInput, SupplierReturn,
    SupplierReturnInput,
};
use business_manager_operations::payments::{
    self, ApplyCreditInput, Payment, PaymentInput, RefundCreditInput,
};
use business_manager_operations::pricing::{self, AppliedPrice, Price, PriceInput};
use business_manager_operations::purchasing::{
    self, Order, OrderInput, Page, PurchaseFilter, Receipt, ReceiptInput as GoodsReceiptInput,
    RecordRef,
};
use business_manager_operations::reports::{self, Report, ReportChoice, ReportFile, ReportRequest};
use business_manager_operations::returns::{self, ReturnInput, ReturnPreview, SaleReturn};
use business_manager_operations::sales::{
    self, DraftRef, PostSaleInput, Quote, Sale, SaleFilter, SaleInput, SalePage,
};
use business_manager_operations::settings::{self, BusinessDetails, BusinessDetailsInput};
use business_manager_operations::stock::{
    self, BalanceFilter, BalancePage, Document, DocumentFilter, DocumentInput, LowStock,
    MovementFilter, MovementPage, Position,
};
use business_manager_operations::suppliers::{
    self, ContactInput, Supplier, SupplierFilter, SupplierInput, SupplierPage, SupplierStatement,
};
use business_manager_operations::transfers::{self, ReceiptInput, Transfer, TransferInput};
use business_manager_operations::OpsError;
use tauri::State;

use crate::database::EncryptedDatabase;
use crate::identity::IdentityState;

async fn run<T: Send + 'static>(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    operation: impl FnOnce(&mut Database, &Actor) -> Result<T, OpsError> + Send + 'static,
) -> Result<T, OpsError> {
    let identity = identity.inner().clone();
    let database = database.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        // Before taking the database lock: the identity service uses it too.
        let actor = identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)?;
        database.with_business(|db| operation(db, &actor))
    })
    .await
    .map_err(|e| OpsError::Storage(e.to_string()))?;
    if let Err(OpsError::Storage(detail)) = &result {
        log::error!("operation failed: {detail}");
    }
    result
}

macro_rules! commands {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty => |$db:ident, $actor:ident| $body:expr;)*) => {$(
        #[tauri::command]
        pub async fn $name(
            identity: State<'_, IdentityState>,
            database: State<'_, Arc<EncryptedDatabase>>,
            $($arg: $ty),*
        ) -> Result<$out, OpsError> {
            run(identity, database, move |$db, $actor| $body).await
        }
    )*};
}

commands! {
    my_permissions() -> MyPermissions => |db, actor|
        context::my_permissions(db, actor);
    business_details() -> BusinessDetails => |db, actor|
        settings::business_details(db, actor);
    update_business_details(input: BusinessDetailsInput) -> BusinessDetails => |db, actor|
        settings::update_business_details(db, actor, &input);
    set_costing_method(method: Method) -> BusinessDetails => |db, actor|
        settings::set_costing_method(db, actor, method);
    dashboard() -> Dashboard => |db, actor|
        insight::dashboard(db, actor);
    list_notices() -> Vec<Notice> => |db, actor|
        notices::list(db, actor);
    notice_audiences() -> Audiences => |db, actor|
        notices::audiences(db, actor);
    post_notice(request_id: String, input: NoticeInput) -> Vec<Notice> => |db, actor|
        notices::post(db, actor, &request_id, &input);
    remove_notice(id: String) -> Vec<Notice> => |db, actor|
        notices::remove(db, actor, &id);
    list_alerts() -> Vec<Alert> => |db, actor|
        insight::alerts(db, actor);
    search_everything(query: String) -> Vec<Hit> => |db, actor|
        insight::search(db, actor, &query);
    sales_report(date_from: String, date_to: String) -> SalesReport => |db, actor|
        insight::sales_report(db, actor, &date_from, &date_to);
    list_categories() -> Vec<Category> => |db, actor|
        catalog::list_categories(db, actor);
    create_category(input: CategoryInput) -> Category => |db, actor|
        catalog::create_category(db, actor, &input);
    update_category(id: String, version: i64, input: CategoryInput) -> Category => |db, actor|
        catalog::update_category(db, actor, &id, version, &input);
    set_category_active(id: String, version: i64, active: bool) -> Category => |db, actor|
        catalog::set_category_active(db, actor, &id, version, active);
    list_units() -> Vec<Unit> => |db, actor|
        catalog::list_units(db, actor);
    create_unit(input: UnitInput) -> Unit => |db, actor|
        catalog::create_unit(db, actor, &input);
    update_unit(id: String, input: UnitInput) -> Unit => |db, actor|
        catalog::update_unit(db, actor, &id, &input);
    list_products(filter: ProductFilter) -> ProductPage => |db, actor|
        catalog::list_products(db, actor, &filter);
    product_options() -> Vec<ProductOption> => |db, actor|
        catalog::product_options(db, actor);
    get_product(id: String) -> ProductDetail => |db, actor|
        catalog::get_product(db, actor, &id);
    create_product(input: ProductInput) -> ProductDetail => |db, actor|
        catalog::create_product(db, actor, &input);
    update_product(id: String, version: i64, input: ProductInput) -> ProductDetail => |db, actor|
        catalog::update_product(db, actor, &id, version, &input);
    set_product_active(id: String, version: i64, active: bool) -> ProductDetail => |db, actor|
        catalog::set_product_active(db, actor, &id, version, active);
    add_product_unit(product_id: String, input: ProductUnitInput) -> ProductDetail => |db, actor|
        catalog::add_product_unit(db, actor, &product_id, &input);
    set_product_unit_use(id: String, for_sale: bool, for_purchase: bool) -> ProductDetail => |db, actor|
        catalog::set_product_unit_use(db, actor, &id, for_sale, for_purchase);
    set_product_barcode(id: String, barcode: Option<String>) -> ProductDetail => |db, actor|
        catalog::set_barcode(db, actor, &id, barcode.as_deref());
    retire_product_unit(id: String) -> ProductDetail => |db, actor|
        catalog::retire_product_unit(db, actor, &id);
    list_prices(product_id: String) -> Vec<Price> => |db, actor|
        pricing::list_prices(db, actor, &product_id);
    set_price(request_id: String, input: PriceInput) -> Price => |db, actor|
        pricing::set_price(db, actor, &request_id, &input);
    remove_price(id: String, reason: String) -> Price => |db, actor|
        pricing::remove_price(db, actor, &id, &reason);
    applicable_price(product_unit_id: String, quantity: String, date: Option<String>) -> Option<AppliedPrice> => |db, actor|
        pricing::applicable_price(db, actor, &product_unit_id, &quantity, date.as_deref());
    list_branches() -> Vec<Branch> => |db, actor|
        locations::list_branches(db, actor);
    create_branch(code: String, name: String) -> Branch => |db, actor|
        locations::create_branch(db, actor, &code, &name);
    list_locations() -> Vec<Location> => |db, actor|
        locations::list_locations(db, actor);
    create_location(input: LocationInput) -> Location => |db, actor|
        locations::create_location(db, actor, &input);
    update_location(id: String, version: i64, input: LocationInput) -> Location => |db, actor|
        locations::update_location(db, actor, &id, version, &input);
    set_location_active(id: String, version: i64, active: bool) -> Location => |db, actor|
        locations::set_location_active(db, actor, &id, version, active);
    list_balances(filter: BalanceFilter) -> BalancePage => |db, actor|
        stock::list_balances(db, actor, &filter);
    low_stock() -> Vec<LowStock> => |db, actor|
        stock::low_stock(db, actor);
    stock_position(location_id: String) -> Position => |db, actor|
        stock::stock_position(db, actor, &location_id);
    list_movements(filter: MovementFilter) -> MovementPage => |db, actor|
        stock::list_movements(db, actor, &filter);
    list_stock_documents(filter: DocumentFilter) -> Vec<Document> => |db, actor|
        stock::list_documents(db, actor, &filter);
    get_stock_document(id: String) -> Document => |db, actor|
        stock::get_document(db, actor, &id);
    create_stock_document(request_id: String, input: DocumentInput) -> Document => |db, actor|
        stock::create_document(db, actor, &request_id, &input);
    approve_stock_document(id: String, note: Option<String>) -> Document => |db, actor|
        stock::approve_document(db, actor, &id, note.as_deref());
    reject_stock_document(id: String, note: String) -> Document => |db, actor|
        stock::reject_document(db, actor, &id, &note);
    reverse_stock_document(id: String, reason: String) -> Document => |db, actor|
        stock::reverse_document(db, actor, &id, &reason);
    list_transfers() -> Vec<Transfer> => |db, actor|
        transfers::list_transfers(db, actor);
    dispatch_transfer(request_id: String, input: TransferInput) -> Transfer => |db, actor|
        transfers::dispatch_transfer(db, actor, &request_id, &input);
    receive_transfer(request_id: String, input: ReceiptInput) -> Transfer => |db, actor|
        transfers::receive_transfer(db, actor, &request_id, &input);
    cancel_transfer(id: String, reason: String) -> Transfer => |db, actor|
        transfers::cancel_transfer(db, actor, &id, &reason);
    list_customers(filter: CustomerFilter) -> CustomerPage => |db, actor|
        customers::list_customers(db, actor, &filter);
    get_customer(id: String) -> Customer => |db, actor|
        customers::get_customer(db, actor, &id);
    create_customer(input: CustomerInput) -> Customer => |db, actor|
        customers::create_customer(db, actor, &input);
    update_customer(id: String, version: i64, input: CustomerInput) -> Customer => |db, actor|
        customers::update_customer(db, actor, &id, version, &input);
    set_customer_active(id: String, version: i64, active: bool) -> Customer => |db, actor|
        customers::set_customer_active(db, actor, &id, version, active);
    configure_customer_credit(id: String, version: i64, allowed: bool, limit: Option<String>) -> Customer => |db, actor|
        customers::configure_credit(db, actor, &id, version, allowed, limit.as_deref());
    customer_openings(customer_id: String) -> Vec<Opening> => |db, actor|
        customers::customer_openings(db, actor, &customer_id);
    record_customer_opening(request_id: String, input: OpeningInput) -> Opening => |db, actor|
        customers::record_opening(db, actor, &request_id, &input);
    remove_customer_opening(id: String, reason: String) -> Opening => |db, actor|
        customers::remove_opening(db, actor, &id, &reason);
    record_supplier_opening(request_id: String, input: SupplierOpeningInput) -> Invoice => |db, actor|
        payables::record_supplier_opening(db, actor, &request_id, &input);
    customer_statement(id: String, date_from: Option<String>, date_to: Option<String>) -> Statement => |db, actor|
        customers::customer_statement(db, actor, &id, date_from.as_deref(), date_to.as_deref());
    quote_sale(input: SaleInput, draft_id: Option<String>) -> Quote => |db, actor|
        sales::quote_draft(db, actor, draft_id.as_deref(), &input);
    save_sale_draft(request_id: String, draft: Option<DraftRef>, input: SaleInput) -> Sale => |db, actor|
        sales::save_draft(db, actor, &request_id, draft.as_ref(), &input);
    discard_sale_draft(draft: DraftRef) -> Sale => |db, actor|
        sales::discard_draft(db, actor, &draft);
    post_sale(request_id: String, input: PostSaleInput) -> Sale => |db, actor|
        sales::post_sale(db, actor, &request_id, &input);
    list_sales(filter: SaleFilter) -> SalePage => |db, actor|
        sales::list_sales(db, actor, &filter);
    get_sale(id: String) -> Sale => |db, actor|
        sales::get_sale(db, actor, &id);
    record_payment(request_id: String, input: PaymentInput) -> Payment => |db, actor|
        payments::record_payment(db, actor, &request_id, &input);
    get_payment(id: String) -> Payment => |db, actor|
        payments::get_payment(db, actor, &id);
    reverse_payment(id: String, reason: String) -> Payment => |db, actor|
        payments::reverse_payment(db, actor, &id, &reason);
    apply_customer_credit(request_id: String, input: ApplyCreditInput) -> String => |db, actor|
        payments::apply_credit(db, actor, &request_id, &input);
    refund_customer_credit(request_id: String, input: RefundCreditInput) -> Payment => |db, actor|
        payments::refund_credit(db, actor, &request_id, &input);
    preview_return(input: ReturnInput) -> ReturnPreview => |db, actor|
        returns::preview_return(db, actor, &input);
    post_return(request_id: String, input: ReturnInput) -> SaleReturn => |db, actor|
        returns::post_return(db, actor, &request_id, &input);
    get_return(id: String) -> SaleReturn => |db, actor|
        returns::get_return(db, actor, &id);
    list_suppliers(filter: SupplierFilter) -> SupplierPage => |db, actor|
        suppliers::list_suppliers(db, actor, &filter);
    get_supplier(id: String) -> Supplier => |db, actor|
        suppliers::get_supplier(db, actor, &id);
    create_supplier(input: SupplierInput) -> Supplier => |db, actor|
        suppliers::create_supplier(db, actor, &input);
    update_supplier(id: String, version: i64, input: SupplierInput) -> Supplier => |db, actor|
        suppliers::update_supplier(db, actor, &id, version, &input);
    set_supplier_active(id: String, version: i64, active: bool) -> Supplier => |db, actor|
        suppliers::set_supplier_active(db, actor, &id, version, active);
    save_supplier_contact(supplier_id: String, contact: Option<RecordRef>, input: ContactInput) -> Supplier => |db, actor|
        suppliers::save_supplier_contact(db, actor, &supplier_id, contact.as_ref().map(|c| (c.id.as_str(), c.version)), &input);
    supplier_statement(id: String, date_from: Option<String>, date_to: Option<String>) -> SupplierStatement => |db, actor|
        suppliers::supplier_statement(db, actor, &id, date_from.as_deref(), date_to.as_deref());
    list_purchase_orders(filter: PurchaseFilter) -> Page<Order> => |db, actor|
        purchasing::list_orders(db, actor, &filter);
    get_purchase_order(id: String) -> Order => |db, actor|
        purchasing::get_order(db, actor, &id);
    save_purchase_order(request_id: String, draft: Option<RecordRef>, input: OrderInput) -> Order => |db, actor|
        purchasing::save_order(db, actor, &request_id, draft.as_ref(), &input);
    approve_purchase_order(order: RecordRef) -> Order => |db, actor|
        purchasing::approve_order(db, actor, &order);
    end_purchase_order(order: RecordRef, reason: String) -> Order => |db, actor|
        purchasing::end_order(db, actor, &order, &reason);
    list_goods_receipts(filter: PurchaseFilter) -> Page<Receipt> => |db, actor|
        purchasing::list_receipts(db, actor, &filter);
    get_goods_receipt(id: String) -> Receipt => |db, actor|
        purchasing::get_receipt(db, actor, &id);
    receive_goods(request_id: String, input: GoodsReceiptInput) -> Receipt => |db, actor|
        purchasing::receive_goods(db, actor, &request_id, &input);
    reverse_goods_receipt(id: String, reason: String) -> Receipt => |db, actor|
        purchasing::reverse_receipt(db, actor, &id, &reason);
    list_supplier_invoices(filter: PurchaseFilter) -> Page<Invoice> => |db, actor|
        payables::list_invoices(db, actor, &filter);
    get_supplier_invoice(id: String) -> Invoice => |db, actor|
        payables::get_invoice(db, actor, &id);
    record_supplier_invoice(request_id: String, input: InvoiceInput) -> Invoice => |db, actor|
        payables::record_invoice(db, actor, &request_id, &input);
    reverse_supplier_invoice(id: String, reason: String) -> Invoice => |db, actor|
        payables::reverse_invoice(db, actor, &id, &reason);
    list_supplier_payments(filter: PurchaseFilter) -> Page<SupplierPayment> => |db, actor|
        payables::list_supplier_payments(db, actor, &filter);
    get_supplier_payment(id: String) -> SupplierPayment => |db, actor|
        payables::get_supplier_payment(db, actor, &id);
    pay_supplier(request_id: String, input: SupplierPaymentInput) -> SupplierPayment => |db, actor|
        payables::pay_supplier(db, actor, &request_id, &input);
    reverse_supplier_payment(id: String, reason: String) -> SupplierPayment => |db, actor|
        payables::reverse_supplier_payment(db, actor, &id, &reason);
    list_supplier_credits(filter: PurchaseFilter) -> Page<SupplierCredit> => |db, actor|
        payables::list_supplier_credits(db, actor, &filter);
    record_supplier_credit(request_id: String, input: CreditInput) -> SupplierCredit => |db, actor|
        payables::record_supplier_credit(db, actor, &request_id, &input);
    apply_supplier_credit(request_id: String, input: InvoiceShare) -> Invoice => |db, actor|
        payables::apply_supplier_credit(db, actor, &request_id, &input);
    receive_supplier_refund(request_id: String, input: SupplierRefundInput) -> SupplierPayment => |db, actor|
        payables::receive_supplier_refund(db, actor, &request_id, &input);
    list_supplier_returns(filter: PurchaseFilter) -> Page<SupplierReturn> => |db, actor|
        payables::list_supplier_returns(db, actor, &filter);
    get_supplier_return(id: String) -> SupplierReturn => |db, actor|
        payables::get_supplier_return(db, actor, &id);
    return_to_supplier(request_id: String, input: SupplierReturnInput) -> SupplierReturn => |db, actor|
        payables::return_to_supplier(db, actor, &request_id, &input);
    list_money_accounts() -> Vec<Account> => |db, actor|
        money::list_accounts(db, actor);
    save_money_account(account: Option<RecordRef>, input: AccountInput) -> Account => |db, actor|
        money::save_account(db, actor, account.as_ref().map(|a| (a.id.as_str(), a.version)), &input);
    set_money_account_active(id: String, version: i64, active: bool) -> Account => |db, actor|
        money::set_account_active(db, actor, &id, version, active);
    list_expense_categories() -> Vec<ExpenseCategory> => |db, actor|
        money::list_expense_categories(db, actor);
    save_expense_category(category: Option<RecordRef>, name: String, active: bool) -> Vec<ExpenseCategory> => |db, actor|
        money::save_expense_category(db, actor, category.as_ref().map(|c| (c.id.as_str(), c.version)), &name, active);
    list_money_records(filter: MoneyFilter) -> Page<MoneyRecord> => |db, actor|
        money::list_records(db, actor, &filter);
    record_money(request_id: String, input: RecordInput) -> MoneyRecord => |db, actor|
        money::create_record(db, actor, &request_id, &input);
    decide_expense(id: String, approve: bool, note: Option<String>) -> MoneyRecord => |db, actor|
        money::decide_expense(db, actor, &id, approve, note.as_deref());
    reverse_money_record(id: String, reason: String) -> MoneyRecord => |db, actor|
        money::reverse_record(db, actor, &id, &reason);
    open_cash_shift(request_id: String, account_id: String, counted: String) -> Shift => |db, actor|
        money::open_shift(db, actor, &request_id, &account_id, &counted);
    submit_money_count(request_id: String, input: CountInput) -> Count => |db, actor|
        money::submit_count(db, actor, &request_id, &input);
    decide_money_count(id: String, accept: bool, note: Option<String>) -> Count => |db, actor|
        money::decide_count(db, actor, &id, accept, note.as_deref());
    list_money_counts(filter: MoneyFilter) -> Vec<Count> => |db, actor|
        money::list_counts(db, actor, &filter);
    list_money_movements(filter: MoneyFilter) -> Page<CashEntry> => |db, actor|
        money::list_entries(db, actor, &filter);
    cash_position(date_from: String, date_to: String) -> CashPosition => |db, actor|
        money::cash_position(db, actor, &date_from, &date_to);
    available_reports() -> Vec<ReportChoice> => |db, actor|
        reports::available_reports(db, actor);
    run_report(request: ReportRequest) -> Report => |db, actor|
        reports::run_report(db, actor, &request);
    export_report(request: ReportRequest) -> ReportFile => |db, actor|
        reports::export_report(db, actor, &request);
    search_audit(filter: AuditFilter) -> AuditPage => |db, actor|
        audit::search(db, actor, &filter);
    audit_actors() -> Vec<AuditActor> => |db, actor|
        audit::actors(db, actor);
}
