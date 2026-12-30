//! What the window may ask for. Nothing here decides anything.

use std::time::Instant;

use business_manager_vendor::{
    Contact, CustomerView, Decision, RequestView, SettingsInput, SettingsView, Terms, Vault,
    months_after,
};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{Dialog, FilePath};

use crate::{Answer, Created, Delivery, Hidden, lock, refused, run};

macro_rules! commands {
    ($($(#[$note:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $out:ty => |$desk:ident| $body:expr;)*) => {$(
        $(#[$note])*
        #[tauri::command]
        pub async fn $name<R: Runtime>(app: AppHandle<R>, $($arg: $ty),*) -> Answer<$out> {
            run(app, move |$desk| $body).await
        }
    )*};
}

commands! {
    /// Whose file is here, or `None` before the first use.
    owner() -> Option<String> => |desk| Ok(Vault::owner(&desk.path)?);
    set_up(username: String, password: Hidden) -> Created => |desk| {
        let (vault, code) = Vault::create(&desk.path, &username, &password.0)?;
        let settings = vault.settings()?;
        *lock(&desk.open) = Some((vault, Instant::now()));
        Ok(Created { settings, recovery_code: code.to_string() })
    };
    bring_in(copy: String, username: String, password: Hidden) -> SettingsView => |desk|
        desk.enter(|| Vault::bring_in(&desk.path, copy.as_ref(), &username, &password.0));
    sign_in(username: String, password: Hidden) -> SettingsView => |desk|
        desk.enter(|| Vault::open(&desk.path, &username, &password.0));
    recover(code: Hidden, new_password: Hidden) -> SettingsView => |desk|
        desk.enter(|| Vault::recover(&desk.path, &code.0, &new_password.0));
    sign_out() -> () => |desk| { *lock(&desk.open) = None; Ok(()) };
    change_password(current: Hidden, new_password: Hidden) -> () => |desk|
        desk.with(|v| v.change_password(&current.0, &new_password.0));
    save_copy(folder: String) -> String => |desk|
        desk.with(|v| Ok(v.save_copy(folder.as_ref())?.to_string_lossy().into_owned()));

    customers() -> Vec<CustomerView> => |desk| desk.with(|v| Ok(v.customers()));
    customer(id: String) -> CustomerView => |desk| desk.with(|v| v.customer(&id));
    read_request(text: String) -> RequestView => |desk| desk.with(|v| v.read_request(&text));
    approve(text: String, terms: Terms, contact: Contact) -> CustomerView => |desk|
        desk.with(|v| v.approve(&text, &terms, &contact));
    renew(id: String, terms: Terms, reason: String) -> CustomerView => |desk|
        desk.with(|v| v.renew(&id, &terms, &reason));
    decide(id: String, decision: Decision, reason: String, message: String) -> CustomerView => |desk|
        desk.with(|v| v.decide(&id, decision, &reason, &message));
    add_computer(id: String, text: String) -> CustomerView => |desk| desk.with(|v| v.add_computer(&id, &text));
    remove_computer(id: String, device_id: String, reason: String) -> CustomerView => |desk|
        desk.with(|v| v.remove_computer(&id, &device_id, &reason));
    set_contact(id: String, contact: Contact) -> CustomerView => |desk| desk.with(|v| v.set_contact(&id, &contact));
    licence_text(id: String) -> String => |desk| desk.with(|v| v.licence_text(&id));
    end_date(starts_on: String, months: u32) -> Option<String> => |_desk| Ok(months_after(&starts_on, months));

    settings() -> SettingsView => |desk| desk.with(|v| v.settings());
    save_settings(input: SettingsInput) -> SettingsView => |desk| desk.with(|v| v.save_settings(&input));
    deliver() -> Delivery => |desk| desk.deliver();
}

fn chosen(path: Option<FilePath>) -> Option<String> {
    path.and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}
fn dialog<R: Runtime>(app: &AppHandle<R>) -> Answer<Dialog<R>> {
    app.try_state::<Dialog<R>>()
        .map(|state| state.inner().clone())
        .ok_or_else(|| refused("The window for choosing files is not available."))
}

/// `None` when the window was closed.
#[tauri::command]
pub async fn choose_folder<R: Runtime>(app: AppHandle<R>) -> Answer<Option<String>> {
    let dialog = dialog(&app)?;
    run(app, move |_| {
        Ok(chosen(dialog.file().blocking_pick_folder()))
    })
    .await
}
#[tauri::command]
pub async fn choose_copy<R: Runtime>(app: AppHandle<R>) -> Answer<Option<String>> {
    let dialog = dialog(&app)?;
    run(app, move |_| {
        let file = dialog
            .file()
            .add_filter("Licence Manager copy", &["bmvault"]);
        Ok(chosen(file.blocking_pick_file()))
    })
    .await
}
