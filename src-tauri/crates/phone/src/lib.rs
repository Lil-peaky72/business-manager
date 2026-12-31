//! What Business Manager asks of an Android phone itself: locking its keys with
//! the phone's own key store, sharing and choosing files, opening WhatsApp or
//! an email, and printing. On other systems this crate is empty.
#![cfg(target_os = "android")]

use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::plugin::{PluginHandle, TauriPlugin};
use tauri::Wry;

static PHONE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

pub fn init() -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new("phone")
        .setup(|_, api| {
            let handle = api.register_android_plugin("com.businessmanager.phone", "PhonePlugin")?;
            let _ = PHONE.set(handle);
            Ok(())
        })
        .build()
}

/// Waits for the answer, so never call this on the main thread.
fn ask<T: DeserializeOwned>(command: &str, what: impl Serialize) -> Result<T, String> {
    PHONE
        .get()
        .ok_or("the phone's services are not ready")?
        .run_mobile_plugin(command, what)
        .map_err(|error| error.to_string())
}

#[derive(Serialize, Deserialize)]
struct Data {
    /// Base64: Java and Rust exchange only text here.
    data: String,
}

/// Locks a secret with a key that never leaves the phone's key store.
pub fn protect(data: String) -> Result<String, String> {
    ask::<Data>("protect", Data { data }).map(|answer| answer.data)
}
pub fn unprotect(data: String) -> Result<String, String> {
    ask::<Data>("unprotect", Data { data }).map(|answer| answer.data)
}

/// Opens a web, `https://wa.me` or `mailto:` address in the app that handles it.
pub fn open(address: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Open<'a> {
        address: &'a str,
    }
    ask::<Nothing>("open", Open { address }).map(|_| ())
}

/// Offers a file to WhatsApp, Drive, email or whatever else the phone has.
pub fn share(path: &str, kind: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Share<'a> {
        path: &'a str,
        kind: &'a str,
    }
    ask::<Nothing>("share", Share { path, kind }).map(|_| ())
}

/// Lets the person choose a file and copies it into `folder`. `None` when they
/// went back without choosing.
pub fn pick(folder: &str) -> Result<Option<String>, String> {
    #[derive(Serialize)]
    struct Pick<'a> {
        folder: &'a str,
    }
    #[derive(Deserialize)]
    struct Picked {
        path: Option<String>,
    }
    ask::<Picked>("pick", Pick { folder }).map(|answer| answer.path)
}

/// Prints the page as it is, through the phone's print service.
pub fn print(title: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Print<'a> {
        title: &'a str,
    }
    ask::<Nothing>("print", Print { title }).map(|_| ())
}

/// An answer that says only that it worked.
#[derive(Deserialize)]
struct Nothing {}
