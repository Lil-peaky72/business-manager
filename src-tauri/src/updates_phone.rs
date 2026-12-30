//! New versions on a phone.
//!
//! Android installs apps itself, so the program only finds the newer version
//! that the vendor published, keeps a copy of the records, and opens its
//! address. Android then accepts it only if the same vendor signed it.
//! The commands are the same as in `updates.rs`, so the screens are too.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use business_manager_operations::OpsError;
use business_manager_sync::{HttpTransport, Request, Transport};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::database::EncryptedDatabase;

const PUBLISHER: &str = "https://api.github.com";
const NEWEST: &str = "/repos/Lil-peaky72/business-manager/releases/latest";
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_LOOK: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    #[default]
    Idle,
    Copying,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current: String,
    pub found: Option<NewVersion>,
    pub stage: Stage,
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVersion {
    pub version: String,
    pub notes: String,
    pub notes_sw: Option<String>,
    #[serde(skip)]
    address: String,
}

#[derive(Default)]
struct Progress {
    found: Option<NewVersion>,
    stage: Stage,
}

#[derive(Default)]
pub struct Updates(Mutex<Progress>);

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version
        .trim_start_matches('v')
        .splitn(3, '.')
        .map(str::parse);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b)), Some(Ok(c))) => Some([a, b, c]),
        _ => None,
    }
}

fn state_of<R: Runtime>(app: &AppHandle<R>) -> UpdateState {
    let updates = app.state::<Updates>();
    let progress = updates.lock();
    UpdateState {
        current: app.package_info().version.to_string(),
        found: progress.found.clone(),
        stage: progress.stage,
        percent: None,
    }
}

fn look<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let answer = HttpTransport::new(PUBLISHER)
        .map_err(|error| error.to_string())?
        .send(&Request {
            method: "GET",
            path: NEWEST.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        })?;
    let found = match answer.status {
        // Nothing was published yet.
        404 => None,
        200 => newer(&answer.body, &app.package_info().version.to_string()),
        status => return Err(format!("the publisher answered {status}")),
    };
    app.state::<Updates>().lock().found = found;
    Ok(())
}

/// The published version, if it is newer and there is an app file for phones.
fn newer(release: &[u8], current: &str) -> Option<NewVersion> {
    let release: serde_json::Value = serde_json::from_slice(release).ok()?;
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    if numbers(version)? <= numbers(current)? {
        return None;
    }
    let address = release["assets"]
        .as_array()?
        .iter()
        .filter_map(|file| file["browser_download_url"].as_str())
        .find(|address| {
            address.starts_with("https://github.com/Lil-peaky72/business-manager/")
                && address.ends_with(".apk")
        })?;
    Some(NewVersion {
        version: version.to_owned(),
        notes: String::new(),
        notes_sw: None,
        address: address.to_owned(),
    })
}

/// Looks now and then while the program is open.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    let spawned = std::thread::Builder::new()
        .name("updates".to_owned())
        .spawn(move || {
            std::thread::sleep(FIRST_LOOK);
            loop {
                let pause = match look(&app) {
                    Ok(()) => LOOK_EVERY,
                    Err(error) => {
                        log::info!("updates: {error}");
                        RETRY_LOOK
                    }
                };
                std::thread::sleep(pause);
            }
        });
    if let Err(error) = spawned {
        log::error!("looking for updates did not start: {error}");
    }
}

#[tauri::command]
pub fn update_state<R: Runtime>(app: AppHandle<R>) -> UpdateState {
    state_of(&app)
}

#[tauri::command]
pub async fn look_for_update<R: Runtime>(app: AppHandle<R>) -> Result<UpdateState, OpsError> {
    let asked = app.clone();
    tauri::async_runtime::spawn_blocking(move || look(&asked))
        .await
        .map_err(|error| OpsError::Storage(error.to_string()))?
        .map_err(|error| {
            log::warn!("updates: {error}");
            OpsError::conflict(
                "New versions could not be checked. Connect to the internet and try again.",
            )
        })?;
    Ok(state_of(&app))
}

/// Copies the records, then opens the download. Android asks the rest.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) -> Result<(), OpsError> {
    let address = {
        let updates = app.state::<Updates>();
        let mut progress = updates.lock();
        if progress.stage != Stage::Idle {
            return Err(OpsError::conflict(
                "The new version is already being installed.",
            ));
        }
        let address = progress
            .found
            .as_ref()
            .map(|found| found.address.clone())
            .ok_or_else(|| OpsError::conflict("There is no new version to install."))?;
        progress.stage = Stage::Copying;
        address
    };
    let database = app.state::<Arc<EncryptedDatabase>>().inner().clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        database.copy_before_update().map_err(|error| {
            log::error!("copy before the update: {error}");
            OpsError::conflict("A copy of your records could not be made, so the new version was not installed. Free some space on this computer and try again.")
        })?;
        tauri_plugin_phone::open(&address).map_err(|error| {
            log::error!("update: {error}");
            OpsError::conflict("The new version could not be downloaded. Check the internet and try again. Nothing was changed.")
        })
    })
    .await
    .map_err(|error| OpsError::Storage(error.to_string()));
    app.state::<Updates>().lock().stage = Stage::Idle;
    done?
}
