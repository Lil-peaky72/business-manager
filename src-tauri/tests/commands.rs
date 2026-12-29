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
        Ok(DatabaseInfo { schema_version: 1 })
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
    assert_eq!(report["database"]["schemaVersion"], 1);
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

#[test]
fn identity_commands_work_over_ipc_and_never_echo_secrets() {
    use business_manager_lib::database::EncryptedDatabase;
    use business_manager_lib::identity::IdentityState;
    use business_manager_lib::key::KeyProtector;
    use tauri::Manager;

    struct Plain;
    impl KeyProtector for Plain {
        fn protect(&self, bytes: &[u8]) -> Result<Vec<u8>, String> {
            Ok(bytes.to_vec())
        }
        fn unprotect(&self, bytes: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
            Ok(zeroize::Zeroizing::new(bytes.to_vec()))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let database = Arc::new(EncryptedDatabase::new(Box::new(Plain)));
    database
        .initialize(&DatabaseContext {
            data_dir: dir.path().to_owned(),
        })
        .unwrap();
    let service: IdentityState =
        Arc::new(business_manager_identity::Identity::new(database.clone()).unwrap());
    let app = business_manager_lib::configure(mock_builder(), database)
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(service);
    let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    let call = |cmd: &str, body: serde_json::Value| {
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&window, request)
            .map(|body| body.deserialize::<serde_json::Value>().unwrap())
    };
    let none = || serde_json::json!({});
    let password = "correct horse battery";

    assert_eq!(call("business_registered", none()).unwrap(), false);
    call(
        "register_business",
        serde_json::json!({"registration": {
            "businessName": "Test Traders", "ownerName": "Test Owner",
            "login": "owner", "password": password
        }}),
    )
    .unwrap();
    let denied = call("business_profile", none()).unwrap_err();
    assert_eq!(denied["code"], "not_authenticated");
    let session = call(
        "login",
        serde_json::json!({"login": "owner", "password": password}),
    )
    .unwrap();
    assert_eq!(session["isOwner"], true);
    assert!(!session.to_string().contains("argon2"));
    assert_eq!(
        call("business_profile", none()).unwrap()["name"],
        "Test Traders"
    );
    call("logout", none()).unwrap();
    assert!(call("current_session", none()).is_err());
}
