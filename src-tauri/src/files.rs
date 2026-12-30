//! Windows' own dialogs for choosing a folder or file.
//!
//! They open from Rust, so the page needs no permission to reach the disk. It
//! receives a path only for a place the person chose.

use business_manager_operations::reports::{self, ReportRequest};
use business_manager_operations::OpsError;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{Dialog, FilePath};

use crate::database::EncryptedDatabase;
use crate::identity::IdentityState;
use bm_core::actor::ActorProvider;

fn dialog<R: Runtime>(app: &AppHandle<R>) -> Result<Dialog<R>, OpsError> {
    app.try_state::<Dialog<R>>()
        .map(|state| state.inner().clone())
        .ok_or(OpsError::Unavailable)
}

fn as_text(path: Option<FilePath>) -> Option<String> {
    path.and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, OpsError> + Send + 'static,
) -> Result<T, OpsError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| OpsError::Storage(e.to_string()))?
}

/// `None` when the person closed the dialog.
#[tauri::command]
pub async fn choose_folder<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, OpsError> {
    let dialog = dialog(&app)?;
    blocking(move || Ok(as_text(dialog.file().blocking_pick_folder()))).await
}

/// Chooses a backup made by this program.
#[tauri::command]
pub async fn choose_backup_file<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, OpsError> {
    let dialog = dialog(&app)?;
    blocking(move || {
        Ok(as_text(
            dialog
                .file()
                .add_filter("Business Manager backup", &["bmbackup"])
                .blocking_pick_file(),
        ))
    })
    .await
}

/// Asks where to save, then writes the report there. Returns the path, or
/// `None` when the person closed the dialog; nothing is recorded then.
#[tauri::command]
pub async fn save_report<R: Runtime>(
    app: AppHandle<R>,
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    request: ReportRequest,
) -> Result<Option<String>, OpsError> {
    let dialog = dialog(&app)?;
    let (identity, database) = (identity.inner().clone(), database.inner().clone());
    blocking(move || {
        let actor = identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)?;
        // Checks the permission before the person chooses a place.
        let name = database
            .with_business(|db| reports::file_name(db, &actor, &request))?;
        let chosen = dialog
            .file()
            .add_filter("CSV, opens in Excel", &["csv"])
            .set_file_name(name)
            .blocking_save_file()
            .and_then(|p| p.into_path().ok());
        let Some(path) = chosen else {
            return Ok(None);
        };
        let file = database.with_business(|db| reports::export_report(db, &actor, &request))?;
        // Without the mark, Excel misreads letters outside English.
        std::fs::write(&path, format!("\u{feff}{}", file.content)).map_err(|e| {
            log::error!("saving a report: {e}");
            OpsError::conflict("The file could not be saved there. Close it if it is open, or choose another place.")
        })?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
}
