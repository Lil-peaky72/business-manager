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

/// The screens' whole path: webview call, session, service, encrypted file.
#[test]
fn milestone_5_operations_work_over_ipc() {
    use business_manager_lib::database::EncryptedDatabase;
    use business_manager_lib::identity::IdentityState;
    use business_manager_lib::key::KeyProtector;
    use serde_json::{json, Value};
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
    // Each start opens the same folder with a new process state, like a restart.
    let start = || {
        let database = Arc::new(EncryptedDatabase::new(Box::new(Plain)));
        let context = DatabaseContext { data_dir: dir.path().to_owned() };
        database.initialize(&context).unwrap();
        let service: IdentityState =
            Arc::new(business_manager_identity::Identity::new(database.clone()).unwrap());
        let app = business_manager_lib::configure(mock_builder(), database.clone())
            .build(mock_context(noop_assets()))
            .unwrap();
        app.manage(service);
        app.manage::<Arc<EncryptedDatabase>>(database);
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        (app, window)
    };
    let call = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, body: Value| {
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }
                .parse()
                .unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(window, request).map(|body| body.deserialize::<Value>().unwrap())
    };
    let login = json!({"login": "owner", "password": "correct horse battery"});

    let (product, store) = {
        let (_app, w) = start();
        call(&w, "register_business", json!({"registration": {
            "businessName": "Test Traders", "ownerName": "Test Owner",
            "login": "owner", "password": "correct horse battery"
        }}))
        .unwrap();
        let refused = call(&w, "list_products", json!({"filter": {}})).unwrap_err();
        assert_eq!(refused["code"], "not_authenticated");
        call(&w, "login", login.clone()).unwrap();
        assert_eq!(call(&w, "my_permissions", json!({})).unwrap()["isOwner"], true);

        let category = call(&w, "create_category", json!({"input": {"name": "Drinks", "parentId": null}})).unwrap();
        let bottle = call(&w, "create_unit", json!({"input": {"name": "Bottle", "symbol": "btl"}})).unwrap();
        let case = call(&w, "create_unit", json!({"input": {"name": "Crate", "symbol": "crt"}})).unwrap();
        let input = json!({"sku": "S-1", "name": "Soda", "description": "", "categoryId": category["id"],
            "baseUnitId": bottle["id"], "qtyScale": 0});
        let product = call(&w, "create_product", json!({"input": input})).unwrap();
        let duplicate = call(&w, "create_product", json!({"input": input})).unwrap_err();
        assert_eq!(duplicate["code"], "conflict");
        let detail = call(&w, "add_product_unit", json!({"productId": product["id"], "input": {
            "unitId": case["id"], "factorNum": 24, "factorDen": 1, "forSale": true, "forPurchase": true
        }}))
        .unwrap();
        let crate_unit = detail["units"][1]["id"].clone();
        let today = call(&w, "my_permissions", json!({})).unwrap()["today"].clone();
        call(&w, "set_price", json!({"requestId": "price-00001", "input": {"productUnitId": crate_unit,
            "minQuantity": null, "unitPrice": "14000", "validFrom": today, "validTo": null}}))
        .unwrap();
        let applied = call(&w, "applicable_price", json!({"productUnitId": crate_unit, "quantity": "2", "date": null})).unwrap();
        assert_eq!(applied["unitPrice"], "14,000");

        let branch = call(&w, "list_branches", json!({})).unwrap()[0]["id"].clone();
        let place = |name: &str| {
            call(&w, "create_location", json!({"input": {"branchId": branch, "kind": "warehouse",
                "name": name, "address": null, "notes": null}}))
            .unwrap()["id"]
                .clone()
        };
        let (store, shop) = (place("Store"), place("Shop"));
        let document = |id: &str, kind: &str, quantity: &str| {
            call(&w, "create_stock_document", json!({"requestId": id, "input": {"docType": kind, "locationId": store,
                "supplierName": null, "reference": null, "reason": null, "postNow": false, "countedAsOf": null,
                "lines": [{"productUnitId": crate_unit, "quantity": quantity, "unitCost": null, "direction": null}]}}))
        };
        document("opening-0001", "opening", "10").unwrap();
        document("receipt-0001", "receipt", "5").unwrap();
        document("receipt-0001", "receipt", "5").unwrap(); // a double click
        let invalid = document("receipt-0002", "receipt", "1.01").unwrap_err();
        assert_eq!((&invalid["code"], &invalid["field"]), (&json!("invalid"), &json!("quantity")));
        let transfer = |id: &str, quantity: &str| {
            call(&w, "dispatch_transfer", json!({"requestId": id, "input": {"fromLocationId": store, "toLocationId": shop,
                "reason": null, "reference": null, "receiveNow": true,
                "lines": [{"productUnitId": crate_unit, "quantity": quantity}]}}))
        };
        assert_eq!(transfer("transfer-001", "99").unwrap_err()["code"], "insufficient_stock");
        assert_eq!(transfer("transfer-002", "3").unwrap()["status"], "completed");

        // A caller cannot smuggle in an identity.
        assert!(call(&w, "create_category", json!({"input": {"name": "X", "parentId": null, "businessId": "other"}})).is_err());
        let events = call(&w, "search_audit", json!({"filter": {}})).unwrap()["events"].clone();
        for action in ["product.created", "price.created", "stock.opening_posted", "stock.receipt_posted", "transfer.received"] {
            assert!(events.as_array().unwrap().iter().any(|e| e["action"] == action), "{action}");
        }
        (product["id"].clone(), store)
    };

    let (_app, w) = start();
    assert!(call(&w, "list_products", json!({"filter": {}})).is_err(), "a restart signs out");
    call(&w, "login", login).unwrap();
    let balances = call(&w, "list_balances", json!({"filter": {"locationId": store}})).unwrap();
    assert_eq!((&balances["items"][0]["productId"], &balances["items"][0]["onHand"]), (&product, &json!("288")));
    assert_eq!(balances["items"][0]["equivalent"], "12 crt");
}
