//! The developer's program over the real IPC layer.

use business_manager_vendor::Vault;
use licence_manager_lib::{Desk, configure};
use serde_json::{Value, json};
use tauri::Manager;
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};

const PASSWORD: &str = "correct horse battery";

struct Program(tauri::WebviewWindow<MockRuntime>);

fn start(folder: &std::path::Path) -> Program {
    let app = configure(mock_builder())
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(Desk::new(folder.to_owned()));
    Program(
        tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap(),
    )
}

impl Program {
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
        get_ipc_response(&self.0, request).map(|b| b.deserialize::<Value>().unwrap())
    }
}

#[test]
fn nothing_works_before_sign_in_and_guessing_is_slowed_down() {
    let pc = tempfile::tempdir().unwrap();
    let p = start(pc.path());
    assert_eq!(p.call("owner", json!({})).unwrap(), Value::Null);
    let who = "developer@example.com";
    let short = p
        .call("set_up", json!({"username": who, "password": "short"}))
        .unwrap_err();
    assert_eq!(short["field"], "password");
    let made = p
        .call("set_up", json!({"username": who, "password": PASSWORD}))
        .unwrap();
    assert_eq!(made["recoveryCode"].as_str().unwrap().split('-').count(), 8);
    assert_eq!(made["settings"]["username"], who);
    assert!(!made.to_string().contains("seed"));
    assert_eq!(p.call("customers", json!({})).unwrap(), json!([]));
    p.call("sign_out", json!({})).unwrap();

    for (cmd, body) in [
        ("customers", json!({})),
        ("settings", json!({})),
        ("deliver", json!({})),
        ("licence_text", json!({"id": "x"})),
        ("save_copy", json!({"folder": pc.path()})),
        (
            "decide",
            json!({"id": "x", "decision": "pause", "reason": "r", "message": ""}),
        ),
    ] {
        let error = p.call(cmd, body).unwrap_err();
        assert_eq!(error["message"], "Sign in again to continue.", "{cmd}");
    }
    assert_eq!(p.call("owner", json!({})).unwrap(), who);
    for _ in 0..5 {
        let error = p
            .call(
                "sign_in",
                json!({"username": who, "password": "wrong horse battery"}),
            )
            .unwrap_err();
        assert_eq!(error["code"], "wrong_password");
    }
    // Now even the right password has to wait.
    let error = p
        .call("sign_in", json!({"username": who, "password": PASSWORD}))
        .unwrap_err();
    assert!(error["message"].as_str().unwrap().contains("Wait"));
    // The program starts again with the same file.
    let p = start(pc.path());
    let settings = p
        .call("sign_in", json!({"username": who, "password": PASSWORD}))
        .unwrap();
    assert_eq!(settings["trialDays"], 14);
    let build: Value = serde_json::from_str(settings["buildText"].as_str().unwrap()).unwrap();
    assert_eq!(build["contact"], who);
    assert_eq!(
        p.call("end_date", json!({"startsOn": "2027-01-01", "months": 12}))
            .unwrap(),
        "2027-12-31"
    );
    let bad = p
        .call("read_request", json!({"text": "hello"}))
        .unwrap_err();
    assert_eq!(bad["field"], "request");
    assert!(
        Vault::owner(&pc.path().join("licences.bmvault"))
            .unwrap()
            .is_some()
    );
}
