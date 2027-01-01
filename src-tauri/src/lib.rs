pub mod access_control;
pub mod access_control_commands;
pub mod database;
pub mod files;
pub mod identity;
pub mod key;
pub mod licence_fetch;
pub mod operations_commands;
#[cfg(any(target_os = "android", test))]
mod published;
pub mod support;
pub mod system_commands;
#[cfg(not(target_os = "android"))]
pub mod updates;
#[cfg(target_os = "android")]
#[path = "updates_phone.rs"]
pub mod updates;
pub mod vendor_notice;
pub mod worker;

use std::sync::{Arc, Mutex};

use bm_core::database::LocalDatabase;
use bm_core::startup::{run_startup, StartupReport};
use tauri::{Manager, Runtime};

pub struct AppState {
    database: Arc<dyn LocalDatabase>,
    /// Stops a retry from overlapping a startup that is still running.
    startup_lock: Arc<Mutex<()>>,
}

impl AppState {
    pub fn new(database: Arc<dyn LocalDatabase>) -> Self {
        Self {
            database,
            startup_lock: Arc::default(),
        }
    }
}

#[tauri::command]
async fn app_startup<R: Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> Result<StartupReport, String> {
    let database = state.database.clone();
    let lock = state.startup_lock.clone();
    let data_dir = app.path().app_local_data_dir().map_err(|e| e.to_string());
    let version = app.package_info().version.to_string();
    // Opening and migrating a database blocks, so keep it off the UI thread.
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        run_startup(database.as_ref(), data_dir, &version, &|line| {
            log::error!("{line}")
        })
    })
    .await
    .map_err(|e| {
        log::error!("startup task failed: {e}");
        "startup_task_failed".to_owned()
    })
}

/// Shared by the application and its tests so both register the same commands.
pub fn configure<R: Runtime>(
    builder: tauri::Builder<R>,
    database: Arc<dyn LocalDatabase>,
) -> tauri::Builder<R> {
    builder
        .manage(AppState::new(database))
        .manage(updates::Updates::default())
        .invoke_handler(tauri::generate_handler![
            app_startup,
            identity::business_registered,
            identity::register_business,
            identity::login,
            identity::logout,
            identity::current_session,
            identity::business_profile,
            identity::change_password,
            identity::list_staff_accounts,
            identity::save_staff_account,
            files::choose_folder,
            files::choose_backup_file,
            files::save_report,
            files::save_import_example,
            files::choose_import_file,
            files::import_list,
            files::share_file,
            files::print_page,
            operations_commands::set_costing_method,
            system_commands::licence_notice,
            system_commands::support_contact,
            system_commands::open_support,
            system_commands::licence_notice_seen,
            updates::update_state,
            updates::look_for_update,
            updates::install_update,
            access_control_commands::list_employees,
            access_control_commands::create_employee,
            access_control_commands::update_employee,
            access_control_commands::set_employee_active,
            access_control_commands::list_roles,
            access_control_commands::list_permissions,
            access_control_commands::role_permissions,
            access_control_commands::create_role,
            access_control_commands::set_role_permissions,
            access_control_commands::list_audit,
            operations_commands::my_permissions,
            operations_commands::business_details,
            operations_commands::update_business_details,
            operations_commands::dashboard,
            operations_commands::list_notices,
            operations_commands::notice_audiences,
            operations_commands::post_notice,
            operations_commands::remove_notice,
            operations_commands::list_alerts,
            operations_commands::search_everything,
            operations_commands::sales_report,
            operations_commands::list_categories,
            operations_commands::create_category,
            operations_commands::update_category,
            operations_commands::set_category_active,
            operations_commands::list_units,
            operations_commands::create_unit,
            operations_commands::update_unit,
            operations_commands::list_products,
            operations_commands::product_options,
            operations_commands::get_product,
            operations_commands::create_product,
            operations_commands::update_product,
            operations_commands::set_product_active,
            operations_commands::add_product_unit,
            operations_commands::set_product_unit_use,
            operations_commands::set_product_barcode,
            operations_commands::retire_product_unit,
            operations_commands::list_prices,
            operations_commands::set_price,
            operations_commands::remove_price,
            operations_commands::applicable_price,
            operations_commands::list_branches,
            operations_commands::create_branch,
            operations_commands::list_locations,
            operations_commands::create_location,
            operations_commands::update_location,
            operations_commands::set_location_active,
            operations_commands::list_balances,
            operations_commands::low_stock,
            operations_commands::stock_position,
            operations_commands::list_movements,
            operations_commands::list_stock_documents,
            operations_commands::get_stock_document,
            operations_commands::create_stock_document,
            operations_commands::approve_stock_document,
            operations_commands::reject_stock_document,
            operations_commands::reverse_stock_document,
            operations_commands::list_transfers,
            operations_commands::dispatch_transfer,
            operations_commands::receive_transfer,
            operations_commands::cancel_transfer,
            operations_commands::list_customers,
            operations_commands::get_customer,
            operations_commands::create_customer,
            operations_commands::update_customer,
            operations_commands::set_customer_active,
            operations_commands::configure_customer_credit,
            operations_commands::customer_openings,
            operations_commands::record_customer_opening,
            operations_commands::remove_customer_opening,
            operations_commands::record_supplier_opening,
            operations_commands::customer_statement,
            operations_commands::quote_sale,
            operations_commands::save_sale_draft,
            operations_commands::discard_sale_draft,
            operations_commands::post_sale,
            operations_commands::list_sales,
            operations_commands::get_sale,
            operations_commands::record_payment,
            operations_commands::get_payment,
            operations_commands::reverse_payment,
            operations_commands::apply_customer_credit,
            operations_commands::refund_customer_credit,
            operations_commands::preview_return,
            operations_commands::post_return,
            operations_commands::get_return,
            operations_commands::list_suppliers,
            operations_commands::get_supplier,
            operations_commands::create_supplier,
            operations_commands::update_supplier,
            operations_commands::set_supplier_active,
            operations_commands::save_supplier_contact,
            operations_commands::supplier_statement,
            operations_commands::list_purchase_orders,
            operations_commands::get_purchase_order,
            operations_commands::save_purchase_order,
            operations_commands::approve_purchase_order,
            operations_commands::end_purchase_order,
            operations_commands::list_goods_receipts,
            operations_commands::get_goods_receipt,
            operations_commands::receive_goods,
            operations_commands::reverse_goods_receipt,
            operations_commands::list_supplier_invoices,
            operations_commands::get_supplier_invoice,
            operations_commands::record_supplier_invoice,
            operations_commands::reverse_supplier_invoice,
            operations_commands::list_supplier_payments,
            operations_commands::get_supplier_payment,
            operations_commands::pay_supplier,
            operations_commands::reverse_supplier_payment,
            operations_commands::list_supplier_credits,
            operations_commands::record_supplier_credit,
            operations_commands::apply_supplier_credit,
            operations_commands::receive_supplier_refund,
            operations_commands::list_supplier_returns,
            operations_commands::get_supplier_return,
            operations_commands::return_to_supplier,
            operations_commands::list_money_accounts,
            operations_commands::save_money_account,
            operations_commands::set_money_account_active,
            operations_commands::list_expense_categories,
            operations_commands::save_expense_category,
            operations_commands::list_money_records,
            operations_commands::record_money,
            operations_commands::decide_expense,
            operations_commands::reverse_money_record,
            operations_commands::open_cash_shift,
            operations_commands::submit_money_count,
            operations_commands::decide_money_count,
            operations_commands::list_money_counts,
            operations_commands::list_money_movements,
            operations_commands::cash_position,
            operations_commands::available_reports,
            operations_commands::run_report,
            operations_commands::export_report,
            system_commands::sync_status,
            system_commands::connect_service,
            system_commands::join_service,
            system_commands::sync_now,
            system_commands::open_branch,
            system_commands::invite_person,
            system_commands::accept_invitation,
            system_commands::sign_in_place,
            system_commands::list_computers,
            system_commands::all_branches,
            system_commands::stock_everywhere,
            system_commands::disconnect_computer,
            system_commands::list_sync_conflicts,
            system_commands::resolve_sync_conflict,
            system_commands::catch_up_after_restore,
            system_commands::finish_restore,
            system_commands::licence_status,
            system_commands::licence_request,
            system_commands::import_licence,
            system_commands::fetch_licence,
            system_commands::system_health,
            system_commands::backup_status,
            system_commands::new_recovery_code,
            system_commands::confirm_recovery_code,
            system_commands::set_backup_settings,
            system_commands::back_up_now,
            system_commands::inspect_backup,
            system_commands::restore_backup,
            system_commands::change_database_key,
            system_commands::export_all_records,
            system_commands::reset_owner_password,
            operations_commands::search_audit,
            operations_commands::audit_actors
        ])
}

#[cfg_attr(target_os = "android", tauri::mobile_entry_point)]
pub fn run() {
    let database = Arc::new(database::EncryptedDatabase::new(key::platform_protector()));
    let service = match business_manager_identity::Identity::new(database.clone()) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            eprintln!("Business Manager failed to start: {error}");
            std::process::exit(1);
        }
    };
    worker::start(database.clone());
    let builder = tauri::Builder::default()
        .manage::<identity::IdentityState>(service)
        .manage::<Arc<database::EncryptedDatabase>>(database.clone());
    // First of all: the database key is locked with the phone's key store.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_phone::init());
    #[cfg(not(target_os = "android"))]
    let builder = builder
        // A second process must never open the same local database.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    let builder = builder
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                // It calls every hour without internet an error; `updates` says it once.
                .level_for("tauri_plugin_updater", log::LevelFilter::Off)
                .build(),
        )
        .setup(|app| {
            updates::start(app.handle().clone());
            Ok(())
        });
    if let Err(error) = configure(builder, database).run(tauri::generate_context!()) {
        log::error!("application failed to run: {error}");
        eprintln!("Business Manager failed to start: {error}");
        std::process::exit(1);
    }
}
