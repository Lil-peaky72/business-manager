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
use business_manager_operations::customers::{
    self, Customer, CustomerFilter, CustomerInput, CustomerPage, Statement,
};
use business_manager_operations::insight::{self, Alert, Dashboard, Health, Hit, SalesReport};
use business_manager_operations::locations::{self, Branch, Location, LocationInput};
use business_manager_operations::payments::{
    self, ApplyCreditInput, Payment, PaymentInput, RefundCreditInput,
};
use business_manager_operations::pricing::{self, AppliedPrice, Price, PriceInput};
use business_manager_operations::returns::{self, ReturnInput, ReturnPreview, SaleReturn};
use business_manager_operations::sales::{
    self, DraftRef, PostSaleInput, Quote, Sale, SaleFilter, SaleInput, SalePage,
};
use business_manager_operations::settings::{self, BusinessDetails, BusinessDetailsInput};
use business_manager_operations::stock::{
    self, BalanceFilter, BalancePage, Document, DocumentFilter, DocumentInput, MovementFilter,
    MovementPage, Position,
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
        database.with_operations(|db| operation(db, &actor))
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
    dashboard() -> Dashboard => |db, actor|
        insight::dashboard(db, actor);
    system_health() -> Health => |db, actor|
        insight::system_health(db, actor);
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
    search_audit(filter: AuditFilter) -> AuditPage => |db, actor|
        audit::search(db, actor, &filter);
    audit_actors() -> Vec<AuditActor> => |db, actor|
        audit::actors(db, actor);
}
