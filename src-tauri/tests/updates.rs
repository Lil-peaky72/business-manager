//! Finding and installing a new version over the real IPC layer, from a server
//! on this computer. The last step, running the installer, is tried on a real
//! Windows computer by `.github/workflows/update-check.yml`.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;

use bm_core::database::{DatabaseContext, LocalDatabase};
use business_manager_lib::database::EncryptedDatabase;
use business_manager_lib::identity::IdentityState;
use business_manager_lib::key::KeyProtector;
use serde_json::{json, Value};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::Manager;

/// A key made for this test, and its signature of `a new version` as 9.9.9.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDM4N0E5Qjc2MTI1MjBCMkMKUldRc0MxSVNkcHQ2T0YvcW5PNlpyYjExT3JWa3VPWXRlREtpa3hmVVB3dW5EWlpiS1pKOVRad1IK";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRc0MxSVNkcHQ2T0NwMEJFL1pJK2x1Z3RYaDVGa05ZeVJiTUE5UXZkTFlLeEFobHFFNlJRVkpJZkJkVkV5aVdUNWNQZjUrZEJjcFlsRmU0U3JwS1ZuL2dDNlQ0Rlo0S0FzPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NjQ2NzY4CWZpbGU6bmV3LmJpbgl2ZXJzaW9uOjkuOS45ClhQaG1LN2hoMndacVFkTk92UDJMdGg3K3dlR3Q2UDQ4a2daSzNabXM2dzltNG9MUnFTVm1FNDFDNXVNME1iSGk1dUJPZllTcmdBdDhlb25KY0NkM0R3PT0K";

struct Plain;
impl KeyProtector for Plain {
    fn protect(&self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        Ok(bytes.to_vec())
    }
    fn unprotect(&self, bytes: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
        Ok(zeroize::Zeroizing::new(bytes.to_vec()))
    }
}

/// Answers `/latest.json` and `/file`, or 404 when nothing was published.
fn publisher(version: Option<&'static str>, file: &'static [u8]) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let base = address.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut line) = (String::new(), String::new());
            reader.read_line(&mut first).unwrap();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let answer = match (version, first.contains("latest.json")) {
                (Some(version), true) => Some(
                    json!({"version": version, "notes": "Faster.", "notesSw": "Haraka zaidi.",
                        "platforms": {"linux-x86_64": {"url": format!("{base}/file"), "signature": SIGNATURE},
                                      "windows-x86_64": {"url": format!("{base}/file"), "signature": SIGNATURE}}})
                    .to_string()
                    .into_bytes(),
                ),
                (Some(_), false) => Some(file.to_vec()),
                (None, _) => None,
            };
            let mut stream = stream;
            let status = if answer.is_some() {
                "200 OK"
            } else {
                "404 Not Found"
            };
            let body = answer.unwrap_or_default();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    address
}

struct App {
    window: tauri::WebviewWindow<tauri::test::MockRuntime>,
    database: Arc<EncryptedDatabase>,
}

fn start(data: &Path, address: &str) -> App {
    let database = Arc::new(EncryptedDatabase::new(Box::new(Plain)));
    database
        .initialize(&DatabaseContext {
            data_dir: data.to_owned(),
        })
        .unwrap();
    let service: IdentityState =
        Arc::new(business_manager_identity::Identity::new(database.clone()).unwrap());
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({"pubkey": PUBLIC_KEY, "endpoints": [format!("{address}/latest.json")],
               "requireSignedVersion": true, "dangerousInsecureTransportProtocol": true}),
    );
    let app = business_manager_lib::configure(
        mock_builder().plugin(tauri_plugin_updater::Builder::new().build()),
        database.clone(),
    )
    .build(context)
    .unwrap();
    app.manage(service);
    app.manage(database.clone());
    let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    App { window, database }
}

impl App {
    fn call(&self, cmd: &str) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            tauri::webview::InvokeRequest {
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
                body: tauri::ipc::InvokeBody::Json(json!({})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|answer| answer.deserialize().unwrap())
    }
    fn message(&self, cmd: &str) -> String {
        self.call(cmd).unwrap_err()["message"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

fn copies(data: &Path) -> usize {
    std::fs::read_dir(data.join("before-update")).map_or(0, |folder| folder.count())
}

#[test]
fn a_published_version_is_found_and_the_records_are_copied_before_it_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    let app = start(dir.path(), &publisher(Some("9.9.9"), b"a new version"));
    assert_eq!(app.call("update_state").unwrap()["found"], Value::Null);
    assert_eq!(
        app.message("install_update"),
        "There is no new version to install."
    );

    // No sign-in is needed for any of this.
    let state = app.call("look_for_update").unwrap();
    assert_eq!(
        state["found"],
        json!({"version": "9.9.9", "notes": "Faster.", "notesSw": "Haraka zaidi."})
    );
    assert_eq!(app.call("update_state").unwrap(), state);
    assert_eq!(copies(dir.path()), 0, "looking changes nothing");

    // It is genuine, but no installer, so the program goes on as before.
    assert_eq!(
        app.message("install_update"),
        "The new version could not be installed. The program works as before."
    );
    assert_eq!(copies(dir.path()), 1);
    assert!(app.database.is_open());
    assert_eq!(app.call("business_registered").unwrap(), json!(false));
    assert_eq!(app.call("update_state").unwrap()["stage"], "idle");
}

#[test]
fn nothing_is_used_that_the_vendor_did_not_sign_for_this_version() {
    let foreign = "The downloaded file did not come from your vendor. It was not used, and nothing was changed.";
    // Another file, and an older file offered as a newer version.
    for (version, file) in [
        ("9.9.9", &b"something else"[..]),
        ("10.0.0", b"a new version"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let app = start(dir.path(), &publisher(Some(version), file));
        app.call("look_for_update").unwrap();
        assert_eq!(app.message("install_update"), foreign);
        assert_eq!(copies(dir.path()), 0);
        assert!(app.database.is_open());
    }
}

#[test]
fn no_published_version_is_no_problem_and_no_internet_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let app = start(dir.path(), &publisher(None, b""));
    assert_eq!(app.call("look_for_update").unwrap()["found"], Value::Null);
    // The same version as this one is not new either.
    let same = tempfile::tempdir().unwrap();
    let app = start(same.path(), &publisher(Some("0.1.0"), b""));
    assert_eq!(app.call("look_for_update").unwrap()["found"], Value::Null);

    let offline = tempfile::tempdir().unwrap();
    let app = start(offline.path(), "http://127.0.0.1:9");
    assert_eq!(
        app.message("look_for_update"),
        "New versions could not be checked. Connect to the internet and try again."
    );
}

/// What customers' programs will trust, as it is built in.
#[test]
fn the_built_in_address_is_safe() {
    let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let updater = &config["plugins"]["updater"];
    assert_eq!(updater["requireSignedVersion"], true);
    assert_eq!(updater["dangerousInsecureTransportProtocol"], Value::Null);
    assert_eq!(updater["allowDowngrades"], Value::Null);
    assert_ne!(updater["pubkey"], PUBLIC_KEY);
    for address in updater["endpoints"].as_array().unwrap() {
        assert!(address.as_str().unwrap().starts_with("https://github.com/"));
    }
}
