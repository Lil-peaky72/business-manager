//! New versions of the program.
//!
//! The program looks for a version that the vendor published and signed. It
//! downloads and installs it only when someone here says so, and keeps a copy
//! of the records first. This works without a sign-in and without an open
//! database, because a new version may be what repairs them; nothing but a
//! newer version signed by the vendor can be installed.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use business_manager_operations::OpsError;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::database::EncryptedDatabase;

/// Not at once, so that opening the program is never slower for it.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Without internet.
const RETRY_LOOK: Duration = Duration::from_secs(30 * 60);
const ANSWER_WITHIN: Duration = Duration::from_secs(30);
/// A slow connection may take its time, but a dead one is given up.
const SILENT_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    #[default]
    Idle,
    Downloading,
    Copying,
    Installing,
}

/// What the screens show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current: String,
    pub found: Option<NewVersion>,
    pub stage: Stage,
    /// How much was downloaded. `None` while that is not known.
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVersion {
    pub version: String,
    pub notes: String,
    pub notes_sw: Option<String>,
}

impl NewVersion {
    fn of(update: &Update) -> Self {
        Self {
            version: update.version.clone(),
            notes: update.body.clone().unwrap_or_default(),
            notes_sw: update.raw_json["notesSw"].as_str().map(str::to_owned),
        }
    }
}

#[derive(Default)]
struct Progress {
    found: Option<Update>,
    stage: Stage,
    received: u64,
    size: Option<u64>,
}

/// Kept by the application while it is open.
#[derive(Default)]
pub struct Updates(Mutex<Progress>);

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enter(&self, stage: Stage) {
        self.lock().stage = stage;
    }

    /// Only one installation at a time.
    fn begin(&self) -> Result<Update, OpsError> {
        let mut progress = self.lock();
        if progress.stage != Stage::Idle {
            return Err(OpsError::conflict(
                "The new version is already being installed.",
            ));
        }
        let update = progress
            .found
            .clone()
            .ok_or_else(|| OpsError::conflict("There is no new version to install."))?;
        progress.stage = Stage::Downloading;
        progress.received = 0;
        progress.size = None;
        Ok(update)
    }

    fn state(&self, current: String) -> UpdateState {
        let progress = self.lock();
        UpdateState {
            current,
            found: progress.found.as_ref().map(NewVersion::of),
            stage: progress.stage,
            percent: percent(progress.received, progress.size),
        }
    }
}

fn percent(received: u64, size: Option<u64>) -> Option<u8> {
    let size = size.filter(|size| *size > 0)?;
    u8::try_from((received.min(size) * 100) / size).ok()
}

fn state_of<R: Runtime>(app: &AppHandle<R>) -> UpdateState {
    app.state::<Updates>()
        .state(app.package_info().version.to_string())
}

async fn look<R: Runtime>(app: &AppHandle<R>) -> Result<(), Error> {
    let database = app.state::<Arc<EncryptedDatabase>>().inner().clone();
    let updater = app
        .updater_builder()
        .timeout(ANSWER_WITHIN)
        // The program ends without returning here, so nothing may be half written.
        .on_before_exit(move || database.close())
        .configure_client(|client| client.read_timeout(SILENT_FOR))
        .build()?;
    let found = match updater.check().await {
        // Nothing was published yet.
        Err(Error::ReleaseNotFound) => None,
        answer => answer?,
    };
    let updates = app.state::<Updates>();
    let mut progress = updates.lock();
    if progress.stage == Stage::Idle {
        progress.found = found;
    }
    Ok(())
}

/// Looks now and then while the program is open.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    let spawned = std::thread::Builder::new()
        .name("updates".to_owned())
        .spawn(move || {
            std::thread::sleep(FIRST_LOOK);
            loop {
                let pause = match tauri::async_runtime::block_on(look(&app)) {
                    Ok(()) => LOOK_EVERY,
                    // Offline is ordinary, so this is no warning.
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

/// When someone asks for it.
#[tauri::command]
pub async fn look_for_update<R: Runtime>(app: AppHandle<R>) -> Result<UpdateState, OpsError> {
    look(&app).await.map_err(|error| {
        log::warn!("updates: {error}");
        OpsError::conflict(
            "New versions could not be checked. Connect to the internet and try again.",
        )
    })?;
    Ok(state_of(&app))
}

/// Downloads the new version, keeps a copy of the records and installs it. On
/// Windows the program then closes, and the installer opens it again.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) -> Result<(), OpsError> {
    let update = app.state::<Updates>().begin()?;
    let done = install(&app, update).await;
    app.state::<Updates>().enter(Stage::Idle);
    if let Err(error) = &done {
        log::error!("update: {error}");
    }
    done
}

async fn install<R: Runtime>(app: &AppHandle<R>, update: Update) -> Result<(), OpsError> {
    log::info!("downloading version {}", update.version);
    let updates = app.state::<Updates>();
    let file = update
        .download(
            |part, size| {
                let mut progress = updates.lock();
                progress.received += part as u64;
                progress.size = size;
            },
            || {},
        )
        .await
        .map_err(|error| {
            log::warn!("update: {error}");
            if is_foreign(&error) {
                OpsError::conflict("The downloaded file did not come from your vendor. It was not used, and nothing was changed.")
            } else {
                OpsError::conflict("The new version could not be downloaded. Check the internet and try again. Nothing was changed.")
            }
        })?;

    updates.enter(Stage::Copying);
    let database = app.state::<Arc<EncryptedDatabase>>().inner().clone();
    let copying = database.clone();
    blocking(move || copying.copy_before_update())
        .await
        .map_err(|error| {
            log::error!("copy before the update: {error}");
            OpsError::conflict("A copy of your records could not be made, so the new version was not installed. Free some space on this computer and try again.")
        })?;

    updates.enter(Stage::Installing);
    blocking(move || {
        update.install(file).map_err(|error| {
            log::error!("update: {error}");
            // It was closed for the installer, which did not start.
            if let Err(error) = database.reopen() {
                log::error!("reopening after an update: {}", error.detail);
            }
            OpsError::conflict(
                "The new version could not be installed. The program works as before.",
            )
        })
    })
    .await
}

fn is_foreign(error: &Error) -> bool {
    matches!(
        error,
        Error::Minisign(_)
            | Error::Base64(_)
            | Error::SignatureUtf8(_)
            | Error::MissingSignedVersion
            | Error::SignedVersionMismatch { .. }
    )
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, OpsError> + Send + 'static,
) -> Result<T, OpsError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| OpsError::Storage(error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_a_whole_percent() {
        assert_eq!(percent(0, None), None);
        assert_eq!(percent(5, Some(0)), None);
        assert_eq!(percent(1, Some(3)), Some(33));
        assert_eq!(percent(9, Some(3)), Some(100));
    }
}
