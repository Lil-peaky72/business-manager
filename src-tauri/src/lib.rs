pub mod access_control;
pub mod access_control_commands;
pub mod database;
pub mod identity;
pub mod key;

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
        .invoke_handler(tauri::generate_handler![
            app_startup,
            identity::business_registered,
            identity::register_business,
            identity::login,
            identity::logout,
            identity::current_session,
            identity::business_profile,
            identity::update_business_profile,
            access_control_commands::list_employees,
            access_control_commands::create_employee,
            access_control_commands::update_employee,
            access_control_commands::set_employee_active,
            access_control_commands::list_roles,
            access_control_commands::list_permissions,
            access_control_commands::role_permissions,
            access_control_commands::create_role,
            access_control_commands::set_role_permissions,
            access_control_commands::list_audit
        ])
}

pub fn run() {
    let database = Arc::new(database::EncryptedDatabase::new(key::platform_protector()));
    let service = match business_manager_identity::Identity::new(database.clone()) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            eprintln!("Business Manager failed to start: {error}");
            std::process::exit(1);
        }
    };
    let builder = tauri::Builder::default()
        .manage::<identity::IdentityState>(service)
        .manage::<Arc<database::EncryptedDatabase>>(database.clone())
        // A second process must never open the same local database.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .build(),
        );
    if let Err(error) = configure(builder, database).run(tauri::generate_context!()) {
        log::error!("application failed to run: {error}");
        eprintln!("Business Manager failed to start: {error}");
        std::process::exit(1);
    }
}
