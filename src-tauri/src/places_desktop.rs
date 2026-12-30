//! Windows' own dialogs.

use std::path::Path;

use business_manager_operations::OpsError;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{Dialog, FilePath};

fn dialog<R: Runtime>(app: &AppHandle<R>) -> Result<Dialog<R>, OpsError> {
    app.try_state::<Dialog<R>>()
        .map(|state| state.inner().clone())
        .ok_or(OpsError::Unavailable)
}

fn as_text(path: Option<FilePath>) -> Option<String> {
    path.and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn folder<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, OpsError> {
    Ok(as_text(dialog(app)?.file().blocking_pick_folder()))
}

pub fn choose<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    kinds: &[&str],
) -> Result<Option<String>, OpsError> {
    Ok(as_text(
        dialog(app)?
            .file()
            .add_filter(label, kinds)
            .blocking_pick_file(),
    ))
}

/// Asks for the place, then lets `write` fill it.
pub fn save<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
    or_plain: bool,
    write: impl FnOnce(&Path) -> Result<(), OpsError>,
) -> Result<Option<String>, OpsError> {
    let mut question = dialog(app)?.file().add_filter("Excel workbook", &["xlsx"]);
    if or_plain {
        question = question.add_filter("CSV, plain table", &["csv"]);
    }
    let chosen = question
        .set_file_name(name)
        .blocking_save_file()
        .and_then(|p| p.into_path().ok());
    let Some(path) = chosen else {
        return Ok(None);
    };
    write(&path)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Windows has its own ways for these two.
pub fn share<R: Runtime>(_: &AppHandle<R>, _: &Path) -> Result<(), OpsError> {
    Err(OpsError::Unavailable)
}
pub fn print(_: &str) -> Result<(), OpsError> {
    Err(OpsError::Unavailable)
}
