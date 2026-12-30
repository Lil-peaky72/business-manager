//! How a customer reaches help and support: the vendor's own email and phone.
//!
//! The addresses are built here from what the vendor put into the program. The
//! screen only says which one to open.

use business_manager_licensing::TrustedKeys;
use business_manager_operations::OpsError;
use serde::{Deserialize, Serialize};

use crate::vendor_notice::Channel;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportContact {
    pub email: Option<String>,
    pub phone: Option<String>,
    /// This build tells the vendor that the program is in use. See `vendor_notice`.
    pub vendor_is_told: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    WhatsApp,
    Email,
}

pub fn contact(trusted: &TrustedKeys) -> SupportContact {
    SupportContact {
        email: trusted.contact.clone().filter(|text| text.contains('@')),
        phone: trusted.phone.clone(),
        vendor_is_told: Channel::built_in().is_some(),
    }
}

/// The address to open, with a message the person can still change.
pub fn address(trusted: &TrustedKeys, by: By, message: &str) -> Result<String, OpsError> {
    let contact = contact(trusted);
    let missing = || OpsError::NotFound("contact");
    Ok(match by {
        By::WhatsApp => {
            let phone = contact.phone.ok_or_else(missing)?;
            let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
            format!("https://wa.me/{digits}?text={}", encoded(message))
        }
        By::Email => {
            let email = contact.email.ok_or_else(missing)?;
            format!(
                "mailto:{}?subject=Business%20Manager&body={}",
                encoded(&email).replace("%40", "@"),
                encoded(message)
            )
        }
    })
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_the_vendors_own_contact() {
        let trusted = TrustedKeys::from_json(
            r#"{"keys":[],"contact":"help@example.com","phone":"+255 700 000 000"}"#,
        )
        .unwrap();
        assert_eq!(
            address(&trusted, By::WhatsApp, "Habari & karibu").unwrap(),
            "https://wa.me/255700000000?text=Habari%20%26%20karibu"
        );
        assert_eq!(
            address(&trusted, By::Email, "A\nB").unwrap(),
            "mailto:help@example.com?subject=Business%20Manager&body=A%0AB"
        );
        let none = TrustedKeys::from_json(r#"{"keys":[]}"#).unwrap();
        assert!(address(&none, By::WhatsApp, "").is_err());
    }
}
