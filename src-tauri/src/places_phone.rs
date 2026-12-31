//! The same on a phone, where a program sees only its own folders.

use std::path::{Path, PathBuf};

use business_manager_operations::OpsError;
use tauri::{AppHandle, Manager, Runtime};

fn problem(detail: impl std::fmt::Display) -> OpsError {
    log::error!("a file on the phone: {detail}");
    OpsError::conflict("The phone could not do that. Try again.")
}

/// Kept until the program is removed, and reached from a computer by USB.
fn own_folder<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, OpsError> {
    let folder = app.path().document_dir().map_err(problem)?;
    std::fs::create_dir_all(&folder).map_err(problem)?;
    Ok(folder)
}

/// For files on their way to another app. The phone may empty it.
fn passing<R: Runtime>(app: &AppHandle<R>, name: &str) -> Result<PathBuf, OpsError> {
    let folder = app.path().app_cache_dir().map_err(problem)?.join(name);
    std::fs::create_dir_all(&folder).map_err(problem)?;
    Ok(folder)
}

/// There is one folder, so nothing is asked.
pub fn folder<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, OpsError> {
    Ok(Some(own_folder(app)?.to_string_lossy().into_owned()))
}

pub fn choose<R: Runtime>(
    app: &AppHandle<R>,
    _label: &str,
    _kinds: &[&str],
) -> Result<Option<String>, OpsError> {
    let folder = passing(app, "chosen")?;
    tauri_plugin_phone::pick(&folder.to_string_lossy()).map_err(problem)
}

/// Writes the file, then offers it to the other apps.
pub fn save<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
    _or_plain: bool,
    write: impl FnOnce(&Path) -> Result<(), OpsError>,
) -> Result<Option<String>, OpsError> {
    let path = passing(app, "made")?.join(name);
    write(&path)?;
    offer(&path)?;
    Ok(Some(name.to_owned()))
}

/// Only files that this program put in its own folder.
pub fn share<R: Runtime>(app: &AppHandle<R>, path: &Path) -> Result<(), OpsError> {
    let own = own_folder(app)?.canonicalize().map_err(problem)?;
    let path = path.canonicalize().map_err(problem)?;
    if !path.starts_with(own) {
        return Err(problem("outside the program's own folder"));
    }
    offer(&path)
}

fn offer(path: &Path) -> Result<(), OpsError> {
    let kind = match path.extension().and_then(|kind| kind.to_str()) {
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("csv") => "text/csv",
        _ => "application/octet-stream",
    };
    tauri_plugin_phone::share(&path.to_string_lossy(), kind).map_err(problem)
}

pub fn print(title: &str) -> Result<(), OpsError> {
    tauri_plugin_phone::print(title).map_err(problem)
}
