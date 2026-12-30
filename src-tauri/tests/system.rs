//! Backup, restore, licence and sync commands over the real IPC layer, with
//! real encrypted files. DPAPI is replaced by a test double.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use bm_core::database::{DatabaseContext, LocalDatabase};
use business_manager_lib::database::{EncryptedDatabase, DATABASE_FILE, KEY_FILE};
use business_manager_lib::identity::IdentityState;
use business_manager_lib::key::KeyProtector;
use business_manager_lib::vendor_notice::{self, Channel};
use business_manager_lib::worker::Worker;
use business_manager_licensing::{self as licensing, TrustedKeys};
use ed25519_dalek::SigningKey;
use serde_json::{json, Value};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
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

struct App {
    window: tauri::WebviewWindow<tauri::test::MockRuntime>,
    database: Arc<EncryptedDatabase>,
    started: bool,
}

/// Starts the program on a data folder, even one it cannot open.
fn start(data: &Path) -> App {
    start_trusting(data, TrustedKeys::default())
}
fn start_trusting(data: &Path, keys: TrustedKeys) -> App {
    let database = Arc::new(EncryptedDatabase::new(Box::new(Plain)).with_licence_keys(keys));
    let started = database
        .initialize(&DatabaseContext {
            data_dir: data.to_owned(),
        })
        .is_ok();
    let service: IdentityState =
        Arc::new(business_manager_identity::Identity::new(database.clone()).unwrap());
    let app = business_manager_lib::configure(mock_builder(), database.clone())
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(service);
    app.manage(database.clone());
    let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    App {
        window,
        database,
        started,
    }
}

impl App {
    fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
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
        get_ipc_response(&self.window, request).map(|b| b.deserialize::<Value>().unwrap())
    }
    fn code(&self, cmd: &str, body: Value) -> String {
        self.call(cmd, body).unwrap_err()["code"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn sign_in(&self, password: &str) -> Result<Value, Value> {
        self.call("login", json!({"login": "owner", "password": password}))
    }
}

const PASSWORD: &str = "correct horse battery";

#[test]
fn a_business_survives_its_computer() {
    let pc = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    let app = start(pc.path());
    app.call(
        "register_business",
        json!({"registration": {"businessName": "Test Traders", "ownerName": "Owner", "login": "owner", "password": PASSWORD}}),
    )
    .unwrap();
    for cmd in [
        "backup_status",
        "new_recovery_code",
        "back_up_now",
        "sync_status",
        "sync_now",
        "list_computers",
        "list_sync_conflicts",
        "licence_status",
        "licence_request",
        "change_database_key",
    ] {
        assert_eq!(app.code(cmd, json!({})), "not_authenticated", "{cmd}");
    }
    let nowhere = json!({"path": "/x", "code": "x"});
    assert_eq!(
        app.code("restore_backup", nowhere.clone()),
        "not_authenticated"
    );
    assert_eq!(app.code("inspect_backup", nowhere), "not_authenticated");
    app.sign_in(PASSWORD).unwrap();

    assert_eq!(
        app.call("sync_status", json!({})).unwrap()["state"],
        "local_only"
    );
    assert_eq!(app.code("sync_now", json!({})), "conflict");
    assert_eq!(
        app.code(
            "connect_service",
            json!({"serverUrl": "http://example.com", "code": "x"})
        ),
        "conflict"
    );
    let licence = app.call("licence_status", json!({})).unwrap();
    assert_eq!(licence["state"], "none");
    assert_eq!(licence["closed"], false);
    assert!(app
        .call("licence_request", json!({}))
        .unwrap()
        .as_str()
        .unwrap()
        .starts_with("BMR1."));

    assert_eq!(app.code("back_up_now", json!({})), "conflict");
    let new = app.call("new_recovery_code", json!({})).unwrap();
    let code = new["code"].as_str().unwrap().to_owned();
    app.call(
        "confirm_recovery_code",
        json!({"id": new["id"], "code": code}),
    )
    .unwrap();
    app.call(
        "set_backup_settings",
        json!({"input": {"folder": drive.path(), "everyDays": 7, "keepLast": null}}),
    )
    .unwrap();
    // The background worker makes the first one without being asked.
    let mut worker = Worker::new(app.database.clone());
    worker.round();
    worker.round();
    let status = app.call("backup_status", json!({})).unwrap();
    assert_eq!(status["backups"].as_array().unwrap().len(), 1);
    assert!(!status.to_string().contains(&code));
    let file = drive
        .path()
        .join(status["backups"][0]["fileName"].as_str().unwrap());

    // The key changes; the same people and records are still there.
    let old_key = fs::read(pc.path().join(KEY_FILE)).unwrap();
    app.call("change_database_key", json!({})).unwrap();
    assert_ne!(fs::read(pc.path().join(KEY_FILE)).unwrap(), old_key);
    assert_eq!(app.code("backup_status", json!({})), "not_authenticated");
    app.sign_in(PASSWORD).unwrap();

    // The disk is damaged. The program cannot open the records, but restores.
    app.call("logout", json!({})).unwrap();
    drop(app);
    // In its own folder: the test window above keeps the first file open for as
    // long as this process lives, and Windows does not move open files.
    let first = pc;
    let pc = tempfile::tempdir().unwrap();
    fs::copy(first.path().join(KEY_FILE), pc.path().join(KEY_FILE)).unwrap();
    let mut bytes = fs::read(first.path().join(DATABASE_FILE)).unwrap();
    bytes[..8192].fill(0x5a);
    fs::write(pc.path().join(DATABASE_FILE), &bytes).unwrap();
    let app = start(pc.path());
    assert!(!app.started);
    assert_eq!(
        app.code("restore_backup", json!({"path": file, "code": "WRONG"})),
        "invalid"
    );
    let shown = app
        .call("inspect_backup", json!({"path": file, "code": code}))
        .unwrap();
    assert_eq!(shown["businessName"], "Test Traders");
    app.call("restore_backup", json!({"path": file, "code": code}))
        .unwrap();
    app.sign_in(PASSWORD).unwrap();
    assert_eq!(
        app.call("system_health", json!({"again": true})).unwrap()["percent"],
        "100"
    );

    // The password is forgotten.
    app.call(
        "reset_owner_password",
        json!({"code": code, "newPassword": "another long password"}),
    )
    .unwrap();
    assert_eq!(app.code("backup_status", json!({})), "not_authenticated");
    assert!(app.sign_in(PASSWORD).is_err());
    app.sign_in("another long password").unwrap();
    let out = app
        .call("export_all_records", json!({"folder": drive.path()}))
        .unwrap();
    assert!(Path::new(out["folder"].as_str().unwrap())
        .join("All records.xlsx")
        .is_file());
    drop(app);
    assert!(start(pc.path()).started);
}

/// The last month is announced; then everyday work closes, and the owner can
/// still take everything out and open it again with a new licence.
#[test]
fn an_ended_licence_closes_work_but_never_the_way_out() {
    let vendor = SigningKey::from_bytes(&[9; 32]);
    let public = vendor.verifying_key().to_bytes();
    let keys = TrustedKeys::from_json(&format!(
        r#"{{"keys":[{{"id":"{}","publicKey":"{}"}}]}}"#,
        licensing::key_id(&public),
        public
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ))
    .unwrap();
    let pc = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    let app = start_trusting(pc.path(), keys);
    app.call(
        "register_business",
        json!({"registration": {"businessName": "Test Traders", "ownerName": "Owner", "login": "owner", "password": PASSWORD}}),
    )
    .unwrap();
    app.sign_in(PASSWORD).unwrap();
    let quiet = app.call("licence_notice", json!({})).unwrap();
    assert_eq!(
        (&quiet["closed"], &quiet["show"]),
        (&json!(false), &json!(false))
    );

    let request = app.call("licence_request", json!({})).unwrap();
    let request = licensing::read_request(request.as_str().unwrap()).unwrap();
    let licence = |serial, ends: &str| {
        licensing::sign_licence(
            &licensing::Licence {
                licence_id: "L-1".into(),
                serial,
                key_id: licensing::key_id(&public),
                business_id: request.business_id.clone(),
                business_name: request.business_name.clone(),
                edition: "standard".into(),
                modules: vec![],
                limits: Default::default(),
                installations: vec![],
                standing: licensing::Standing::Active,
                issued_on: "2026-01-01".into(),
                starts_on: "2026-01-01".into(),
                ends_on: Some(ends.into()),
                refresh_by: None,
                grace_days: 0,
                online_every_days: None,
                message: String::new(),
            },
            &vendor,
        )
    };
    // Staff and settings made while it was open.
    app.call(
        "create_employee",
        json!({"input": {"employeeNumber": "E1", "fullName": "Amina", "phone": null, "email": null, "jobTitle": null, "homeBranchId": null}}),
    )
    .unwrap();
    let ended = app
        .call("import_licence", json!({"text": licence(1, "2026-01-31")}))
        .unwrap();
    assert_eq!(ended["closed"], true);
    assert_eq!(
        app.call("licence_notice", json!({})).unwrap()["closed"],
        true
    );
    for cmd in [
        "my_permissions",
        "dashboard",
        "list_branches",
        "list_staff_accounts",
    ] {
        assert_eq!(app.code(cmd, json!({})), "licence_ended", "{cmd}");
    }
    assert_eq!(
        app.call("list_employees", json!({"includeInactive": true}))
            .unwrap_err(),
        json!("The licence has ended.")
    );
    let out = app
        .call("export_all_records", json!({"folder": drive.path()}))
        .unwrap();
    let staff = fs::read_to_string(
        Path::new(out["folder"].as_str().unwrap()).join("Complete copy/employee.csv"),
    )
    .unwrap();
    assert!(staff.contains("Amina"));
    let code = app.call("new_recovery_code", json!({})).unwrap();
    app.call(
        "confirm_recovery_code",
        json!({"id": code["id"], "code": code["code"]}),
    )
    .unwrap();
    app.call(
        "set_backup_settings",
        json!({"input": {"folder": drive.path(), "everyDays": null, "keepLast": null}}),
    )
    .unwrap();
    app.call("back_up_now", json!({})).unwrap();

    app.call("import_licence", json!({"text": licence(2, "2099-01-31")}))
        .unwrap();
    let staff = app
        .call("list_employees", json!({"includeInactive": true}))
        .unwrap();
    assert_eq!(staff[0]["full_name"], "Amina");
    app.call("dashboard", json!({})).unwrap();
}

/// One file at a fixed address, as the vendor would publish it.
fn vendor_address(file: Arc<std::sync::Mutex<Option<String>>>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = [0; 4096];
            let length = stream.read(&mut asked).unwrap();
            let asked = String::from_utf8_lossy(&asked[..length]);
            assert!(
                asked.starts_with("GET /") && !asked.contains("Traders"),
                "{asked}"
            );
            let (status, body) = match &*file.lock().unwrap() {
                Some(body) => (200, body.clone()),
                None => (404, "Not Found".to_owned()),
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    address
}

/// The developer's own program and the customer's, with only the internet between them.
#[test]
fn the_developers_decision_arrives_without_anyone_pasting_it() {
    use business_manager_vendor::{publish, Contact, Decision, SettingsInput, Terms, Vault};
    let desk = tempfile::tempdir().unwrap();
    let online = tempfile::tempdir().unwrap();
    let (mut vault, _) = Vault::create(
        &desk.path().join("licences.bmvault"),
        "developer@example.com",
        PASSWORD,
    )
    .unwrap();
    vault
        .save_settings(&SettingsInput {
            contact: "developer@example.com".into(),
            phone: String::new(),
            trial_days: Some(14),
            place: "folder".into(),
            target: online.path().to_str().unwrap().into(),
            branch: String::new(),
            address: "https://example.com/licences".into(),
            token: None,
        })
        .unwrap();
    let file = Arc::new(std::sync::Mutex::new(None));
    let mut keys = vault.trusted().unwrap();
    keys.address = Some(vendor_address(file.clone()));

    let pc = tempfile::tempdir().unwrap();
    let app = start_trusting(pc.path(), keys);
    app.call(
        "register_business",
        json!({"registration": {"businessName": "Test Traders", "ownerName": "Owner", "login": "owner", "password": PASSWORD}}),
    )
    .unwrap();
    app.sign_in(PASSWORD).unwrap();
    let status = app.call("licence_status", json!({})).unwrap();
    assert_eq!(
        (&status["trial"], &status["daysLeft"], &status["canFetch"]),
        (&json!(true), &json!(14), &json!(true))
    );
    let early = app.call("fetch_licence", json!({})).unwrap_err();
    assert!(early["message"].as_str().unwrap().contains("not approved"));

    let put_online = |vault: &mut Vault| {
        let (place, parcels) = vault.outgoing().unwrap();
        let (done, problem) = publish::send(&place, &parcels);
        assert!(problem.is_none());
        vault.mark_published(&done).unwrap();
        let sent = fs::read_to_string(online.path().join(&parcels[0].name)).unwrap();
        *file.lock().unwrap() = Some(sent);
    };
    let request = app.call("licence_request", json!({})).unwrap();
    let terms = Terms {
        edition: "Standard".into(),
        starts_on: "2026-01-01".into(),
        ends_on: Some("2099-12-31".into()),
        grace_days: 0,
        online_every_days: None,
        branches: None,
        computers: Some(1),
        users: None,
        message: String::new(),
    };
    let id = vault
        .approve(request.as_str().unwrap(), &terms, &Contact::default())
        .unwrap()
        .id;
    put_online(&mut vault);
    // The owner asks for it at once.
    let status = app.call("fetch_licence", json!({})).unwrap();
    assert_eq!(
        (&status["state"], &status["trial"]),
        (&json!("valid"), &json!(false))
    );
    // A pause arrives in the background, and closes everyday work.
    vault
        .decide(&id, Decision::Pause, "Not paid", "Please call me.")
        .unwrap();
    put_online(&mut vault);
    app.call("dashboard", json!({})).unwrap();
    Worker::new(app.database.clone()).round();
    assert_eq!(app.code("dashboard", json!({})), "licence_ended");
    let notice = app.call("licence_notice", json!({})).unwrap();
    assert_eq!(
        (&notice["closed"], &notice["message"]),
        (&json!(true), &json!("Please call me."))
    );
    vault.decide(&id, Decision::Resume, "", "").unwrap();
    put_online(&mut vault);
    app.call("fetch_licence", json!({})).unwrap();
    app.call("dashboard", json!({})).unwrap();
}

/// An older backup must not bring back a licence that was paused since, on the
/// computer that already knows about the pause.
#[test]
fn an_older_backup_does_not_undo_a_paused_licence() {
    let vendor = SigningKey::from_bytes(&[9; 32]);
    let public = vendor.verifying_key().to_bytes();
    let keys = || {
        TrustedKeys::from_json(&format!(
            r#"{{"keys":[{{"id":"{}","publicKey":"{}"}}],"trialDays":14}}"#,
            licensing::key_id(&public),
            hex(&public)
        ))
        .unwrap()
    };
    let pc = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    let app = start_trusting(pc.path(), keys());
    app.call(
        "register_business",
        json!({"registration": {"businessName": "Test Traders", "ownerName": "Owner", "login": "owner", "password": PASSWORD}}),
    )
    .unwrap();
    app.sign_in(PASSWORD).unwrap();
    let request = app.call("licence_request", json!({})).unwrap();
    let request = licensing::read_request(request.as_str().unwrap()).unwrap();
    let licence = |serial, standing, issued: &str| {
        licensing::sign_licence(
            &licensing::Licence {
                licence_id: "L-1".into(),
                serial,
                key_id: licensing::key_id(&public),
                business_id: request.business_id.clone(),
                business_name: request.business_name.clone(),
                edition: "standard".into(),
                modules: vec![],
                limits: Default::default(),
                installations: vec![],
                standing,
                issued_on: issued.into(),
                starts_on: "2026-01-01".into(),
                ends_on: Some("2099-01-31".into()),
                refresh_by: None,
                grace_days: 0,
                online_every_days: None,
                message: String::new(),
            },
            &vendor,
        )
    };
    let give = |app: &App, text: String| {
        app.call("import_licence", json!({"text": text})).unwrap()["closed"].clone()
    };
    assert_eq!(
        give(&app, licence(1, licensing::Standing::Active, "2026-01-01")),
        false
    );
    let code = app.call("new_recovery_code", json!({})).unwrap();
    app.call(
        "confirm_recovery_code",
        json!({"id": code["id"], "code": code["code"]}),
    )
    .unwrap();
    app.call(
        "set_backup_settings",
        json!({"input": {"folder": drive.path(), "everyDays": null, "keepLast": null}}),
    )
    .unwrap();
    let made = app.call("back_up_now", json!({})).unwrap();
    let file = drive.path().join(made["fileName"].as_str().unwrap());

    assert_eq!(
        give(
            &app,
            licence(2, licensing::Standing::Suspended, "2026-01-02")
        ),
        true
    );
    assert_eq!(app.code("dashboard", json!({})), "licence_ended");
    app.call(
        "restore_backup",
        json!({"path": file, "code": code["code"]}),
    )
    .unwrap();
    app.sign_in(PASSWORD).unwrap();
    assert_eq!(app.code("dashboard", json!({})), "licence_ended");
    assert_eq!(
        app.call("licence_status", json!({})).unwrap()["state"],
        "suspended"
    );
    // It is remembered after closing the program as well, and a real renewal
    // still opens it.
    drop(app);
    let app = start_trusting(pc.path(), keys());
    app.sign_in(PASSWORD).unwrap();
    assert_eq!(app.code("dashboard", json!({})), "licence_ended");
    assert_eq!(
        give(&app, licence(3, licensing::Standing::Active, "2026-01-03")),
        false
    );
    app.call("dashboard", json!({})).unwrap();
    // The records were checked in the background work and by request.
    Worker::new(app.database.clone()).round();
    let health = app.call("system_health", json!({"again": false})).unwrap();
    assert_eq!(health["percent"], "100");
    let again = app.call("system_health", json!({"again": true})).unwrap();
    assert!(again["checkedAt"].as_str() >= health["checkedAt"].as_str());
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Answers every notice with the next status, and keeps what it was told.
fn phone(answers: Vec<u16>) -> (Channel, Arc<std::sync::Mutex<Vec<Value>>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = heard.clone();
    std::thread::spawn(move || {
        for status in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            kept.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
            )
            .unwrap();
        }
    });
    let name = "test-channel".to_owned();
    (Channel { address, name }, heard)
}

#[test]
fn the_vendors_phone_hears_of_a_new_business_once() {
    let public = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
    let keys = TrustedKeys::from_json(&format!(
        r#"{{"keys":[{{"id":"{}","publicKey":"{}"}}],"trialDays":14,"contact":"help@example.com","phone":"+255700000000"}}"#,
        licensing::key_id(&public),
        hex(&public)
    ))
    .unwrap();
    let pc = tempfile::tempdir().unwrap();
    let app = start_trusting(pc.path(), keys);
    let (channel, heard) = phone(vec![503, 200]);
    // Before there is a business there is nothing to tell.
    assert!(!vendor_notice::send(&app.database, &channel).unwrap());
    app.call(
        "register_business",
        json!({"registration": {"businessName": "Duka la Asha", "ownerName": "Asha Private", "login": "asha", "password": PASSWORD}}),
    )
    .unwrap();
    // A busy service is asked again; an answer ends it.
    assert!(vendor_notice::send(&app.database, &channel).is_err());
    assert!(vendor_notice::send(&app.database, &channel).unwrap());
    assert!(!vendor_notice::send(&app.database, &channel).unwrap());
    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 2);
    let told = &heard[1];
    assert_eq!(told["topic"], "test-channel");
    assert_eq!(told["title"], "Started: Duka la Asha");
    // No one's name, and nothing beyond the four fields of a request.
    assert!(!told.to_string().contains("Private"));
    let text = told["message"].as_str().unwrap();
    let request = licensing::read_request(text.lines().last().unwrap()).unwrap();
    assert_eq!(request.business_name, "Duka la Asha");

    // Help is there for someone who cannot sign in.
    assert_eq!(
        app.call("support_contact", json!({})).unwrap(),
        json!({"email": "help@example.com", "phone": "+255700000000", "vendorIsTold": Channel::built_in().is_some()})
    );
}
