//! The developer's program for approving and controlling licences.
//!
//! It holds the signing key, so it is a separate program that customers never
//! receive. Rules live in `business-manager-vendor`; this file only connects
//! them to the window. Nothing works until the username and password open the
//! file, and a while without use closes it again.

mod commands;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use business_manager_vendor::{SettingsView, Vault, VendorError, publish};
use serde::{Deserialize, Serialize, Serializer};
use tauri::{AppHandle, Manager, Runtime, State};
use zeroize::Zeroizing;

const IDLE: Duration = Duration::from_secs(15 * 60);
const FILE: &str = "licences.bmvault";

/// The same shape the customers' program uses, so the screens can share pieces.
#[derive(Debug)]
pub struct Problem(VendorError);

impl From<VendorError> for Problem {
    fn from(error: VendorError) -> Self {
        Self(error)
    }
}
impl Serialize for Problem {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (code, field) = match &self.0 {
            VendorError::WrongPassword => ("wrong_password", None),
            VendorError::WrongCode => ("invalid", Some("code")),
            VendorError::Invalid { field, .. } => ("invalid", Some(*field)),
            VendorError::Refused(_) => ("refused", None),
            VendorError::File(_) => ("file", None),
        };
        serde_json::json!({"code": code, "message": self.0.to_string(), "field": field})
            .serialize(serializer)
    }
}
type Answer<T> = Result<T, Problem>;

fn refused(message: &str) -> Problem {
    Problem(VendorError::Refused(message.to_owned()))
}

/// A password or code in transit: wiped on drop and never printed.
#[derive(Deserialize)]
#[serde(from = "String")]
pub struct Hidden(Zeroizing<String>);
impl From<String> for Hidden {
    fn from(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

/// The open file and when it was last used.
pub struct Desk {
    path: PathBuf,
    open: Mutex<Option<(Vault, Instant)>>,
    /// Slows down guessing: when the next try is allowed, and how many failed.
    tries: Mutex<(u32, Option<Instant>)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Desk {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            path: folder.join(FILE),
            open: Mutex::new(None),
            tries: Mutex::new((0, None)),
        }
    }

    fn with<T>(&self, work: impl FnOnce(&mut Vault) -> Result<T, VendorError>) -> Answer<T> {
        let mut slot = lock(&self.open);
        if slot
            .as_ref()
            .is_some_and(|(_, used)| used.elapsed() >= IDLE)
        {
            *slot = None;
        }
        let Some((vault, used)) = slot.as_mut() else {
            return Err(refused("Sign in again to continue."));
        };
        *used = Instant::now();
        Ok(work(vault)?)
    }

    fn enter(&self, open: impl FnOnce() -> Result<Vault, VendorError>) -> Answer<SettingsView> {
        let mut tries = lock(&self.tries);
        if tries.1.is_some_and(|until| Instant::now() < until) {
            return Err(refused(
                "Too many wrong attempts. Wait half a minute, then try again.",
            ));
        }
        match open() {
            Ok(vault) => {
                *tries = (0, None);
                let settings = vault.settings()?;
                *lock(&self.open) = Some((vault, Instant::now()));
                Ok(settings)
            }
            Err(error) => {
                if matches!(error, VendorError::WrongPassword | VendorError::WrongCode) {
                    tries.0 += 1;
                    if tries.0 >= 5 {
                        tries.1 = Some(Instant::now() + Duration::from_secs(30));
                    }
                }
                Err(error.into())
            }
        }
    }

    /// Puts approvals online. The file is not held while the internet answers.
    fn deliver(&self) -> Answer<Delivery> {
        let (place, parcels) = self.with(|vault| vault.outgoing())?;
        if parcels.is_empty() {
            return Ok(Delivery {
                sent: 0,
                problem: None,
            });
        }
        let (done, problem) = publish::send(&place, &parcels);
        self.with(|vault| vault.mark_published(&done))?;
        Ok(Delivery {
            sent: done.len(),
            problem: problem.map(|p| p.to_string()),
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    sent: usize,
    /// The approval itself is saved; only putting it online failed.
    problem: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    settings: SettingsView,
    /// Shown once, to be written on paper.
    recovery_code: String,
}

pub(crate) async fn run<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    work: impl FnOnce(&Desk) -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let desk: State<'_, Desk> = app.state();
        work(&desk)
    })
    .await
    .map_err(|e| Problem(VendorError::File(e.to_string())))?
}

pub fn configure<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::owner,
        commands::set_up,
        commands::bring_in,
        commands::sign_in,
        commands::recover,
        commands::sign_out,
        commands::change_password,
        commands::save_copy,
        commands::customers,
        commands::customer,
        commands::read_request,
        commands::approve,
        commands::renew,
        commands::decide,
        commands::add_computer,
        commands::remove_computer,
        commands::set_contact,
        commands::licence_text,
        commands::end_date,
        commands::settings,
        commands::save_settings,
        commands::deliver,
        commands::choose_folder,
        commands::choose_copy,
    ])
}

pub fn start() {
    let builder = tauri::Builder::default()
        // Two processes writing the same file could lose an approval.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(Desk::new(app.path().app_local_data_dir()?));
            Ok(())
        });
    if let Err(error) = configure(builder).run(tauri::generate_context!()) {
        eprintln!("Licence Manager failed to start: {error}");
        std::process::exit(1);
    }
}
