//! Calls the real command through Tauri's IPC layer with a mock window.

use std::sync::Arc;

use bm_core::database::*;
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};

struct Healthy;
impl LocalDatabase for Healthy {
    fn initialize(&self, _: &DatabaseContext) -> Result<(), DatabaseError> {
        Ok(())
    }
    fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
        Ok(DatabaseInfo { schema_version: 2 })
    }
}

struct Broken;
impl LocalDatabase for Broken {
    fn initialize(&self, _: &DatabaseContext) -> Result<(), DatabaseError> {
        Err(DatabaseError {
            code: DatabaseErrorCode::MigrationFailed,
            detail: "secret".into(),
        })
    }
    fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
        unreachable!()
    }
}

fn invoke(database: Arc<dyn LocalDatabase>) -> serde_json::Value {
    let app = business_manager_lib::configure(mock_builder(), database)
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let request = tauri::webview::InvokeRequest {
        cmd: "app_startup".into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .unwrap(),
        body: Default::default(),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(&window, request)
        .unwrap()
        .deserialize()
        .unwrap()
}

#[test]
fn startup_command_is_callable() {
    let report = invoke(Arc::new(Healthy));
    assert_eq!(report["outcome"], "started");
    assert_eq!(report["database"]["schemaVersion"], 2);
    assert_eq!(report["config"]["language"], "en");
}

#[test]
fn startup_command_reports_failure_without_leaking_detail() {
    let report = invoke(Arc::new(Broken));
    assert_eq!(report["outcome"], "failed");
    assert_eq!(report["step"], "database_initialize");
    assert_eq!(report["code"], "migration_failed");
    assert!(!report.to_string().contains("secret"));
}
