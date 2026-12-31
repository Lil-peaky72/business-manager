//! Choosing a folder or file, and saving one.
//!
//! On Windows its own dialogs open from Rust, so the page needs no permission
//! to reach the disk: it receives a path only for a place the person chose. On
//! a phone there are no folders to choose, so a finished file is offered to
//! WhatsApp, Drive, email or whatever else the person has.

use business_manager_operations::import::{self, ImportKind, ImportOptions, ImportResult};
use business_manager_operations::reports::{self, ReportRequest};
use business_manager_operations::OpsError;
use business_manager_workbook::{read_rows, write_report, write_template};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Runtime, State};

use crate::database::EncryptedDatabase;
use crate::identity::IdentityState;
use bm_core::actor::{Actor, ActorProvider};

#[cfg(target_os = "android")]
#[path = "places_phone.rs"]
mod places;
#[cfg(not(target_os = "android"))]
#[path = "places_desktop.rs"]
mod places;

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
    blocking(move || places::folder(&app)).await
}

/// Chooses a backup made by this program.
#[tauri::command]
pub async fn choose_backup_file<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, OpsError> {
    blocking(move || places::choose(&app, "Business Manager backup", &["bmbackup"])).await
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
    let (identity, database) = (identity.inner().clone(), database.inner().clone());
    blocking(move || {
        let actor = identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)?;
        // Checks the permission before the person chooses a place.
        let name = database.with_business(|db| reports::file_name(db, &actor, &request))?;
        places::save(&app, &format!("{name}.xlsx"), true, |path| {
            write_chosen(&database, &actor, &request, path)
        })
    })
    .await
}

fn not_saved(detail: impl std::fmt::Display) -> OpsError {
    log::error!("saving a file: {detail}");
    OpsError::conflict(
        "The file could not be saved there. Close it if it is open, or choose another place.",
    )
}

/// Writes the report in the kind of file its name asks for.
pub fn write_chosen(
    database: &EncryptedDatabase,
    actor: &Actor,
    request: &ReportRequest,
    path: &Path,
) -> Result<(), OpsError> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
    {
        let file = database.with_business(|db| reports::export_report(db, actor, request))?;
        return std::fs::write(path, file.content).map_err(not_saved);
    }
    let table = database.with_business(|db| reports::export_table(db, actor, request))?;
    write_report(&table, path).map_err(not_saved)
}

/// Saves an empty list to fill in, with an explanation of each column.
#[tauri::command]
pub async fn save_import_example<R: Runtime>(
    app: AppHandle<R>,
    kind: ImportKind,
) -> Result<Option<String>, OpsError> {
    let name = format!("{} to fill in.xlsx", kind.title());
    blocking(move || {
        places::save(&app, &name, false, |path| {
            write_template(kind, path).map_err(not_saved)
        })
    })
    .await
}

/// Chooses a list to bring in.
#[tauri::command]
pub async fn choose_import_file<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, OpsError> {
    blocking(move || places::choose(&app, "Excel or CSV list", &["xlsx", "xls", "ods", "csv"]))
        .await
}

/// On a phone: offers a backup, or the downloaded records, to another app. The
/// phone can be lost, so a copy that stays on it is not enough.
#[tauri::command]
pub async fn share_file<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), OpsError> {
    blocking(move || places::share(&app, Path::new(&path))).await
}

/// On a phone: prints the open page. On Windows the page does this itself.
#[tauri::command]
pub async fn print_page(title: String) -> Result<(), OpsError> {
    blocking(move || places::print(&title)).await
}

/// Reads a chosen list. Without `commit` it only says what would happen.
#[tauri::command]
pub async fn import_list(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    path: String,
    options: ImportOptions,
    commit: bool,
) -> Result<ImportResult, OpsError> {
    let (identity, database) = (identity.inner().clone(), database.inner().clone());
    blocking(move || {
        let actor = identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)?;
        let rows = read_rows(Path::new(&path), options.kind)?;
        database.with_business(|db| import::import(db, &actor, &options, &rows, commit))
    })
    .await
}
