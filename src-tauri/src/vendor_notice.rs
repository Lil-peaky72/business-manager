//! Tells the vendor's phone that a business uses the program, through ntfy.
//!
//! What a notice holds is decided in `business_manager_licensing::usage`. The
//! channel is given when the program is built, because its name is all that
//! someone needs to read it; without one nothing is ever sent.

use business_manager_licensing::usage;
use business_manager_operations::OpsError;
use business_manager_sync::{HttpTransport, Request, Transport};
use ed25519_dalek::SigningKey;

use crate::database::EncryptedDatabase;

const ADDRESS: &str = "https://ntfy.sh";
const CHANNEL: Option<&str> = option_env!("BM_NOTICE_CHANNEL");

pub struct Channel {
    pub address: String,
    pub name: String,
}

impl Channel {
    pub fn built_in() -> Option<Self> {
        // Kept in one piece by the compiler, because `scripts/sign-phone-app.sh`
        // writes the name into a finished phone app.
        Self::named(std::hint::black_box(CHANNEL)?)
    }

    /// Nothing for an empty name, or for the zeros that wait for a name.
    fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.trim_start_matches("bm-").bytes().all(|b| b == b'0') {
            return None;
        }
        Some(Self {
            address: ADDRESS.to_owned(),
            name: name.to_owned(),
        })
    }
}

/// Sends the one notice that is due. Whether there was one.
pub fn send(database: &EncryptedDatabase, channel: &Channel) -> Result<bool, OpsError> {
    let trusted = database.licence_keys();
    let key = SigningKey::from_bytes(&database.device_key()?);
    let version = env!("CARGO_PKG_VERSION");
    let Some(notice) = database.with_operations(|db| usage::due(db, trusted, &key, version))?
    else {
        return Ok(false);
    };
    let body = serde_json::json!({
        "topic": channel.name,
        "title": notice.title,
        "message": notice.text,
        "tags": [match notice.kind {
            usage::Kind::Started => "tada",
            usage::Kind::TrialEnded => "hourglass",
            usage::Kind::InUse => "white_check_mark",
        }],
        "priority": if notice.kind == usage::Kind::InUse { 2 } else { 4 },
    });
    // The database is not held while the internet answers, or does not.
    let answer = HttpTransport::new(&channel.address)
        .map_err(|_| OpsError::conflict("The notice address is not usable."))?
        .send(&Request {
            method: "POST",
            path: "/".into(),
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        })
        .map_err(|_| OpsError::conflict("The notice could not be sent."))?;
    if answer.status != 200 {
        return Err(OpsError::conflict("The notice was not accepted."));
    }
    database.with_operations(|db| usage::arrived(db, notice.kind))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_without_a_channel_name_has_no_channel() {
        let name = |text: &str| Channel::named(text).map(|channel| channel.name);
        assert_eq!(name(""), None);
        assert_eq!(name("  "), None);
        assert_eq!(name(&format!("bm-{}", "0".repeat(61))), None);
        assert_eq!(name("bm-0a1b2c   ").as_deref(), Some("bm-0a1b2c"));
    }
}
