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
    let app = business_manager_lib::configure(mock_builder(), database.clone())
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(service);
    app.manage(database);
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
    // The owner can record an expense at once: there are kinds to choose from.
    let kinds = call("list_expense_categories", none()).unwrap();
    assert!(kinds
        .as_array()
        .unwrap()
        .iter()
        .any(|kind| kind["name"] == "Rent"));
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
        let context = DatabaseContext {
            data_dir: dir.path().to_owned(),
        };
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
        get_ipc_response(window, request).map(|body| body.deserialize::<Value>().unwrap())
    };
    let login = json!({"login": "owner", "password": "correct horse battery"});

    let (product, store) = {
        let (_app, w) = start();
        call(
            &w,
            "register_business",
            json!({"registration": {
                "businessName": "Test Traders", "ownerName": "Test Owner",
                "login": "owner", "password": "correct horse battery"
            }}),
        )
        .unwrap();
        let refused = call(&w, "list_products", json!({"filter": {}})).unwrap_err();
        assert_eq!(refused["code"], "not_authenticated");
        call(&w, "login", login.clone()).unwrap();
        assert_eq!(
            call(&w, "my_permissions", json!({})).unwrap()["isOwner"],
            true
        );

        let category = call(
            &w,
            "create_category",
            json!({"input": {"name": "Drinks", "parentId": null}}),
        )
        .unwrap();
        let bottle = call(
            &w,
            "create_unit",
            json!({"input": {"name": "Bottle", "symbol": "btl"}}),
        )
        .unwrap();
        let case = call(
            &w,
            "create_unit",
            json!({"input": {"name": "Crate", "symbol": "crt"}}),
        )
        .unwrap();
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
        call(
            &w,
            "set_price",
            json!({"requestId": "price-00001", "input": {"productUnitId": crate_unit,
            "minQuantity": null, "unitPrice": "14000", "validFrom": today, "validTo": null}}),
        )
        .unwrap();
        let applied = call(
            &w,
            "applicable_price",
            json!({"productUnitId": crate_unit, "quantity": "2", "date": null}),
        )
        .unwrap();
        assert_eq!(applied["unitPrice"], "14,000");

        let branch = call(&w, "list_branches", json!({})).unwrap()[0]["id"].clone();
        let place = |name: &str| {
            call(
                &w,
                "create_location",
                json!({"input": {"branchId": branch, "kind": "warehouse",
                "name": name, "address": null, "notes": null}}),
            )
            .unwrap()["id"]
                .clone()
        };
        let (store, shop) = (place("Store"), place("Shop"));
        let document = |id: &str, kind: &str, quantity: &str| {
            call(
                &w,
                "create_stock_document",
                json!({"requestId": id, "input": {"docType": kind, "locationId": store,
                "supplierName": null, "reference": null, "reason": null, "postNow": false, "countedAsOf": null,
                "lines": [{"productUnitId": crate_unit, "quantity": quantity, "unitCost": null, "direction": null}]}}),
            )
        };
        document("opening-0001", "opening", "10").unwrap();
        document("receipt-0001", "receipt", "5").unwrap();
        document("receipt-0001", "receipt", "5").unwrap(); // a double click
        let invalid = document("receipt-0002", "receipt", "1.01").unwrap_err();
        assert_eq!(
            (&invalid["code"], &invalid["field"]),
            (&json!("invalid"), &json!("quantity"))
        );
        let transfer = |id: &str, quantity: &str| {
            call(
                &w,
                "dispatch_transfer",
                json!({"requestId": id, "input": {"fromLocationId": store, "toLocationId": shop,
                "reason": null, "reference": null, "receiveNow": true,
                "lines": [{"productUnitId": crate_unit, "quantity": quantity}]}}),
            )
        };
        assert_eq!(
            transfer("transfer-001", "99").unwrap_err()["code"],
            "insufficient_stock"
        );
        assert_eq!(
            transfer("transfer-002", "3").unwrap()["status"],
            "completed"
        );

        // Milestone 6: a part-paid credit sale, a payment and a return.
        let customer = call(
            &w,
            "create_customer",
            json!({"input": {"name": "Juma", "phone": null, "note": null}}),
        )
        .unwrap();
        let customer = call(
            &w,
            "configure_customer_credit",
            json!({"id": customer["id"], "version": customer["version"],
            "allowed": true, "limit": "100,000"}),
        )
        .unwrap();
        let cart = json!({"locationId": shop, "customerId": customer["id"], "note": null,
            "lines": [{"productUnitId": crate_unit, "quantity": "2", "unitPrice": null, "discount": null}]});
        assert_eq!(
            call(&w, "quote_sale", json!({"input": cart})).unwrap()["total"],
            "28,000"
        );
        let draft = call(
            &w,
            "save_sale_draft",
            json!({"requestId": "draft-00001", "draft": null, "input": cart}),
        )
        .unwrap();
        let post = json!({"requestId": "sale-000001", "input": {
            "draft": {"id": draft["id"], "version": draft["version"]}, "sale": null, "expectedTotal": "28,000", "useCredit": null,
            "payment": {"amount": "8000", "tender": {"method": "mobile_money", "reference": "QX1", "allowRepeatedReference": false}}}});
        let sale = call(&w, "post_sale", post.clone()).unwrap();
        assert_eq!(call(&w, "post_sale", post).unwrap()["id"], sale["id"]);
        assert_eq!(
            (&sale["number"], &sale["paymentState"], &sale["outstanding"]),
            (
                &json!("MAIN-SAL-000001"),
                &json!("part_paid"),
                &json!("20,000")
            )
        );
        let paid = call(&w, "record_payment", json!({"requestId": "payment-0001", "input": {"customerId": customer["id"], "branchId": branch,
            "amount": "15000", "tender": {"method": "cash", "reference": null}, "note": null, "allocations": null}})).unwrap();
        assert_eq!(paid["allocations"][0]["saleNumber"], "MAIN-SAL-000001");
        let back = json!({"saleId": sale["id"], "reason": "Too many", "refund": {"method": "cash", "reference": null},
            "lines": [{"saleLineId": sale["lines"][0]["id"], "quantity": "1", "disposition": "restock", "note": null}]});
        let preview = call(&w, "preview_return", json!({"input": back})).unwrap();
        assert_eq!(
            (&preview["reducesDebt"], &preview["refundable"]),
            (&json!("5,000"), &json!("9,000"))
        );
        let returned = call(
            &w,
            "post_return",
            json!({"requestId": "return-00001", "input": back}),
        )
        .unwrap();
        assert_eq!(returned["refund"]["amount"], "9,000");
        assert_eq!(
            call(&w, "get_customer", json!({"id": customer["id"]})).unwrap()["balance"],
            "0"
        );
        let statement = call(
            &w,
            "customer_statement",
            json!({"id": customer["id"], "dateFrom": null, "dateTo": null}),
        )
        .unwrap();
        assert_eq!(
            (
                statement["entries"].as_array().unwrap().len(),
                &statement["closingBalance"]
            ),
            (5, &json!("0"))
        );
        assert_eq!(
            call(&w, "list_sales", json!({"filter": {"search": "juma"}})).unwrap()["items"][0]
                ["returnState"],
            "partial"
        );
        let mut forged = cart.clone();
        forged["actorUserId"] = json!("someone");
        assert!(call(&w, "quote_sale", json!({"input": forged})).is_err());

        // The dashboard, search, notifications and reports read the same records.
        let board = call(&w, "dashboard", json!({})).unwrap();
        assert_eq!(
            (
                &board["salesThisMonth"]["value"],
                &board["salesThisMonth"]["changePercent"]
            ),
            (&json!("14,000"), &Value::Null)
        );
        assert_eq!(
            (&board["productsInStock"]["value"], &board["team"]["value"]),
            (&json!("1"), &json!("1"))
        );
        assert_eq!(board["roles"], json!([{"role": "Owner", "count": 1}]));
        let health = call(&w, "system_health", json!({"again": true})).unwrap();
        assert_eq!(
            (
                &health["percent"],
                health["checks"].as_array().unwrap().len()
            ),
            (&json!("100"), 7)
        );
        assert!(call(&w, "list_alerts", json!({})).unwrap().is_array());
        let notice = json!({"text": "We close at 4.", "branchId": null, "employeeId": null, "shownUntil": null});
        let posted = call(
            &w,
            "post_notice",
            json!({"requestId": "notice-0001", "input": notice}),
        )
        .unwrap();
        assert_eq!(
            (&posted[0]["audience"], &posted[0]["mayRemove"]),
            (&json!("business"), &json!(true))
        );
        assert_eq!(
            call(&w, "notice_audiences", json!({})).unwrap()["wholeBusiness"],
            true
        );
        call(&w, "remove_notice", json!({"id": posted[0]["id"]})).unwrap();
        assert_eq!(call(&w, "list_notices", json!({})).unwrap(), json!([]));
        // Without a central service there is nobody to invite.
        let place = call(&w, "sign_in_place", json!({})).unwrap();
        assert_eq!(
            (&place["takesInvitations"], &place["byManager"]),
            (&json!(false), &json!(false))
        );
        let hits = call(&w, "search_everything", json!({"query": "juma"})).unwrap();
        assert!(hits
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["kind"] == "customer" && hit["id"] == customer["id"]));
        let report = call(
            &w,
            "sales_report",
            json!({"dateFrom": today, "dateTo": today}),
        )
        .unwrap();
        assert_eq!(
            (
                &report["sold"],
                &report["returned"],
                &report["net"],
                &report["received"],
                &report["refunded"]
            ),
            (
                &json!("28,000"),
                &json!("14,000"),
                &json!("14,000"),
                &json!("23,000"),
                &json!("9,000")
            )
        );
        // Milestones 7 to 9: buy, pay, count the cash and read the reports.
        let supplier = call(&w, "create_supplier", json!({"input": {"name": "Mills"}})).unwrap();
        let order = call(
            &w,
            "save_purchase_order",
            json!({"requestId": "order-000001", "draft": null, "input": {
            "supplierId": supplier["id"], "locationId": store, "expectedDate": null, "note": null,
            "lines": [{"productUnitId": crate_unit, "quantity": "2", "unitCost": "10000"}]}}),
        )
        .unwrap();
        let order = call(
            &w,
            "approve_purchase_order",
            json!({"order": {"id": order["id"], "version": order["version"]}}),
        )
        .unwrap();
        let delivery = call(
            &w,
            "receive_goods",
            json!({"requestId": "goods-000001", "input": {"orderId": order["id"],
            "lines": [{"orderLineId": order["lines"][0]["id"], "quantity": "2"}]}}),
        )
        .unwrap();
        call(&w, "record_supplier_invoice", json!({"requestId": "bill-0000001", "input": {"supplierId": supplier["id"], "branchId": branch,
            "invoiceDate": today, "total": "20,000", "lines": [{"receiptLineId": delivery["lines"][0]["id"], "quantity": "2", "amount": "20000"}]}})).unwrap();
        // 15,000 came in as cash and 9,000 was refunded, so 6,000 is there to pay with.
        let pay = |id: &str, amount: &str| {
            call(
                &w,
                "pay_supplier",
                json!({"requestId": id, "input": {"supplierId": supplier["id"],
            "branchId": branch, "amount": amount, "tender": {"method": "cash", "reference": null}}}),
            )
        };
        assert_eq!(
            pay("supplier-0001", "6001").unwrap_err()["code"],
            "conflict"
        );
        assert_eq!(
            pay("supplier-0002", "6000").unwrap()["number"],
            "MAIN-SPY-000001"
        );
        assert_eq!(
            call(&w, "supplier_statement", json!({"id": supplier["id"]})).unwrap()
                ["closingBalance"],
            "14,000"
        );
        let accounts = call(&w, "list_money_accounts", json!({})).unwrap();
        assert_eq!(
            (&accounts[0]["kind"], &accounts[0]["balance"]),
            (&json!("cash"), &json!("0"))
        );
        assert_eq!(
            call(
                &w,
                "cash_position",
                json!({"dateFrom": today, "dateTo": today})
            )
            .unwrap()["closing"],
            "8,000"
        );
        for kind in call(&w, "available_reports", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
        {
            let request = json!({"kind": kind["kind"], "dateFrom": today, "dateTo": today});
            assert!(
                call(&w, "run_report", json!({"request": request})).unwrap()["columns"].is_array(),
                "{kind}"
            );
        }
        let details = json!({"name": "Test Traders", "timeZone": "Africa/Dar_es_Salaam", "locale": "en-TZ",
            "taxNumber": null, "address": "Arusha", "phone": null, "email": null});
        assert_eq!(
            call(&w, "update_business_details", json!({"input": details})).unwrap()["address"],
            "Arusha"
        );
        assert_eq!(
            call(&w, "business_details", json!({})).unwrap()["address"],
            "Arusha"
        );

        // A caller cannot smuggle in an identity.
        assert!(call(
            &w,
            "create_category",
            json!({"input": {"name": "X", "parentId": null, "businessId": "other"}})
        )
        .is_err());
        let events = call(&w, "search_audit", json!({"filter": {}})).unwrap()["events"].clone();
        for action in [
            "product.created",
            "price.created",
            "stock.opening_posted",
            "stock.receipt_posted",
            "transfer.received",
            "sale.posted",
            "payment.received",
            "return.posted",
            "payment.refunded",
            "business.updated",
        ] {
            assert!(
                events
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["action"] == action),
                "{action}"
            );
        }
        (product["id"].clone(), store)
    };

    let (_app, w) = start();
    assert!(
        call(&w, "list_products", json!({"filter": {}})).is_err(),
        "a restart signs out"
    );
    call(&w, "login", login).unwrap();
    let balances = call(
        &w,
        "list_balances",
        json!({"filter": {"locationId": store}}),
    )
    .unwrap();
    assert_eq!(
        (
            &balances["items"][0]["productId"],
            &balances["items"][0]["onHand"]
        ),
        (&product, &json!("336"))
    );
    assert_eq!(balances["items"][0]["equivalent"], "14 crt");
}
