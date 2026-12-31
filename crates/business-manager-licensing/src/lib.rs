//! Licences: what they say, how they are signed, and what state they are in.
//!
//! The vendor signs a licence for one business. The app checks it offline with
//! public keys built into it, and holds no private key. During the last month the
//! owner is told every day to download the records. After the last day everyday
//! work closes. Downloading, backup, restore and entering a new licence never
//! close, and nothing is deleted.

pub mod installed;
pub mod parcel;
pub mod usage;

use std::fmt;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LICENCE_MARK: &str = "BML1";
const REQUEST_MARK: &str = "BMR1";
const MAX_TEXT: usize = 20_000;

/// What the vendor builds into the app: the public keys it trusts, and how the
/// vendor works. More than one key may be listed while keys change.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedKeys {
    keys: Vec<TrustedKey>,
    /// Where approvals are published, if they also travel by internet.
    #[serde(default)]
    pub address: Option<String>,
    /// How a customer reaches the vendor, shown beside the licence.
    #[serde(default)]
    pub contact: Option<String>,
    /// The vendor's phone number, for calls and WhatsApp.
    #[serde(default)]
    pub phone: Option<String>,
    /// Days a new business may work before it has a licence. `None` for ever.
    #[serde(default)]
    pub trial_days: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrustedKey {
    id: String,
    public_key: String,
}

impl TrustedKeys {
    /// Reads `{"keys":[{"id":"…","publicKey":"…"}],"address":…,"contact":…,"trialDays":…}`.
    pub fn from_json(text: &str) -> Result<Self, LicenceError> {
        let keys: Self = serde_json::from_str(text).map_err(|_| LicenceError::Unreadable)?;
        for key in &keys.keys {
            let bytes = hex::decode(&key.public_key).map_err(|_| LicenceError::Unreadable)?;
            if key_id(&bytes) != key.id {
                return Err(LicenceError::Unreadable);
            }
        }
        Ok(keys)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    fn find(&self, id: &str) -> Option<VerifyingKey> {
        let key = self.keys.iter().find(|k| k.id == id)?;
        let bytes: [u8; 32] = hex::decode(&key.public_key).ok()?.try_into().ok()?;
        VerifyingKey::from_bytes(&bytes).ok()
    }
}

pub fn key_id(public_key: &[u8]) -> String {
    hex::encode(Sha256::digest(public_key))[..16].to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenceError {
    Unreadable,
    /// Signed by a key this version does not know, or changed after signing.
    NotGenuine,
}

impl fmt::Display for LicenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "This is not a complete licence. Copy the whole text again.",
            Self::NotGenuine => "This licence was not issued for this program, or it was changed.",
        })
    }
}

/// `None` means not limited.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub branches: Option<u32>,
    pub computers: Option<u32>,
    pub users: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    Active,
    Suspended,
    Revoked,
}

/// A computer the licence was issued for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Installation {
    pub device_id: String,
    pub key_id: String,
}

/// Everything a licence says. It names a business and its limits, and nothing
/// about what the business does. Dates are YYYY-MM-DD in UTC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Licence {
    pub licence_id: String,
    /// Rises with every change; the highest one received counts.
    pub serial: i64,
    pub key_id: String,
    pub business_id: String,
    pub business_name: String,
    pub edition: String,
    /// Empty means every module.
    pub modules: Vec<String>,
    pub limits: Limits,
    /// Empty means any computer of the business.
    pub installations: Vec<Installation>,
    pub standing: Standing,
    pub issued_on: String,
    pub starts_on: String,
    /// The last day it is valid. `None` for a licence without an end.
    pub ends_on: Option<String>,
    /// The day by which a newer copy should have been fetched.
    pub refresh_by: Option<String>,
    /// Days after `ends_on` before the licence counts as expired. Set per
    /// licence by the vendor, so no period is built into the program.
    pub grace_days: u32,
    /// The program must reach the vendor's address at least this often, so that
    /// a pause arrives. `None`: it may stay offline until the licence ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online_every_days: Option<u32>,
    /// A short note from the vendor to the customer, such as why it was paused.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

fn is_date(value: &str) -> bool {
    days(value).is_some()
}

/// Days since 1970-01-01 of a real calendar date.
pub fn days(date: &str) -> Option<i64> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| {
        let part = &date[range];
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<i64>().ok())
            .flatten()
    };
    let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let length = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + i64::from(leap),
        _ => return None,
    };
    if !(1..=length).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

impl Licence {
    /// The last day of work: the end date and the days allowed after it.
    pub fn closes_on(&self) -> Option<String> {
        let end = self.ends_on.as_deref().and_then(days)?;
        Some(date(end + i64::from(self.grace_days)))
    }

    /// Checks that the vendor's tool never signs something meaningless.
    pub fn check(&self) -> Result<(), &'static str> {
        let text = |value: &str, max| !value.trim().is_empty() && value.chars().count() <= max;
        if !text(&self.licence_id, 64) || self.serial < 1 || !text(&self.key_id, 64) {
            return Err("the licence has no identity");
        }
        if !text(&self.business_id, 64)
            || !text(&self.business_name, 160)
            || !text(&self.edition, 40)
        {
            return Err("name the business and the edition");
        }
        if !is_date(&self.issued_on)
            || !is_date(&self.starts_on)
            || self.ends_on.as_deref().is_some_and(|d| !is_date(d))
            || self.refresh_by.as_deref().is_some_and(|d| !is_date(d))
        {
            return Err("write dates as YYYY-MM-DD");
        }
        if self
            .ends_on
            .as_ref()
            .is_some_and(|end| *end < self.starts_on)
        {
            return Err("the licence ends before it starts");
        }
        if self
            .online_every_days
            .is_some_and(|n| !(1..=366).contains(&n))
        {
            return Err("ask for the internet every 1 to 366 days");
        }
        if self.message.chars().count() > 300 || self.message.chars().any(char::is_control) {
            return Err("keep the message under 300 plain characters");
        }
        if [
            self.limits.branches,
            self.limits.computers,
            self.limits.users,
        ]
        .contains(&Some(0))
        {
            return Err("a limit is at least one");
        }
        Ok(())
    }
}

fn signed_text(mark: &str, body: &str) -> String {
    format!("{mark}\n{body}")
}

fn write(mark: &str, value: &impl Serialize, key: &SigningKey) -> String {
    let body = hex::encode(serde_json::to_vec(value).expect("plain data serialises"));
    let signature = key.sign(signed_text(mark, &body).as_bytes());
    format!("{mark}.{body}.{}", hex::encode(signature.to_bytes()))
}

/// Splits a text into its body and signature, ignoring the line breaks and
/// spaces that e-mail adds, and any greeting before it or thanks after it.
fn read(mark: &str, text: &str) -> Result<(String, Signature), LicenceError> {
    if text.len() > MAX_TEXT {
        return Err(LicenceError::Unreadable);
    }
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let (_, rest) = compact
        .rsplit_once(&format!("{mark}."))
        .ok_or(LicenceError::Unreadable)?;
    let (body, signature) = rest.split_once('.').ok_or(LicenceError::Unreadable)?;
    let signature = signature
        .get(..2 * Signature::BYTE_SIZE)
        .ok_or(LicenceError::Unreadable)?;
    let signature = hex::decode(signature)
        .ok()
        .and_then(|b| Signature::from_slice(&b).ok())
        .ok_or(LicenceError::Unreadable)?;
    Ok((body.to_owned(), signature))
}

fn decode<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, LicenceError> {
    let bytes = hex::decode(body).map_err(|_| LicenceError::Unreadable)?;
    serde_json::from_slice(&bytes).map_err(|_| LicenceError::Unreadable)
}

/// Signs a licence. Only the vendor's tool calls this.
pub fn sign_licence(licence: &Licence, key: &SigningKey) -> String {
    write(LICENCE_MARK, licence, key)
}

/// Reads a licence and checks who signed it.
pub fn verify_licence(text: &str, trusted: &TrustedKeys) -> Result<Licence, LicenceError> {
    let (body, signature) = read(LICENCE_MARK, text)?;
    let licence: Licence = decode(&body)?;
    trusted
        .find(&licence.key_id)
        .ok_or(LicenceError::NotGenuine)?
        .verify_strict(signed_text(LICENCE_MARK, &body).as_bytes(), &signature)
        .map_err(|_| LicenceError::NotGenuine)?;
    Ok(licence)
}

/// What a computer tells the vendor to get a licence. Nothing about the
/// business's records is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivationRequest {
    pub business_id: String,
    pub business_name: String,
    pub device_id: String,
    pub public_key: String,
    pub app_version: String,
}

pub fn write_request(request: &ActivationRequest, device_key: &SigningKey) -> String {
    write(REQUEST_MARK, request, device_key)
}

/// Reads a request and checks that its sender holds the key it names.
pub fn read_request(text: &str) -> Result<ActivationRequest, LicenceError> {
    let (body, signature) = read(REQUEST_MARK, text)?;
    let request: ActivationRequest = decode(&body)?;
    let key: [u8; 32] = hex::decode(&request.public_key)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(LicenceError::Unreadable)?;
    VerifyingKey::from_bytes(&key)
        .map_err(|_| LicenceError::Unreadable)?
        .verify_strict(signed_text(REQUEST_MARK, &body).as_bytes(), &signature)
        .map_err(|_| LicenceError::NotGenuine)?;
    Ok(request)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// No licence has been imported.
    None,
    Valid,
    /// Valid, but a newer copy should have been fetched by now.
    RefreshDue,
    /// Past its end, inside the days the vendor allowed.
    Grace,
    Expired,
    NotStarted,
    Suspended,
    Revoked,
    /// Issued for other computers of this business.
    OtherComputer,
    /// Paid, but it must reach the vendor's address before work goes on.
    NeedsInternet,
}

/// The state on a given day, and the last day before it gets worse.
pub fn state_on(
    licence: &Licence,
    today: &str,
    device_id: &str,
    device_key_id: &str,
) -> (State, Option<String>) {
    let now = days(today).unwrap_or(i64::MAX);
    match licence.standing {
        Standing::Revoked => return (State::Revoked, None),
        Standing::Suspended => return (State::Suspended, None),
        Standing::Active => {}
    }
    if !licence.installations.is_empty()
        && !licence
            .installations
            .iter()
            .any(|i| i.device_id == device_id && i.key_id == device_key_id)
    {
        return (State::OtherComputer, None);
    }
    if days(&licence.starts_on).is_none_or(|start| now < start) {
        return (State::NotStarted, Some(licence.starts_on.clone()));
    }
    if let Some(end) = licence.ends_on.as_deref().and_then(days)
        && now > end
    {
        return if now <= end + i64::from(licence.grace_days) {
            (
                State::Grace,
                Some(date(end + i64::from(licence.grace_days))),
            )
        } else {
            (State::Expired, None)
        };
    }
    if licence
        .refresh_by
        .as_deref()
        .and_then(days)
        .is_some_and(|by| now > by)
    {
        return (State::RefreshDue, licence.ends_on.clone());
    }
    (State::Valid, licence.ends_on.clone())
}

/// The inverse of [`days`].
pub fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The UTC day of a Unix time in seconds.
pub fn day_of(unix_seconds: u64) -> String {
    date(i64::try_from(unix_seconds / 86_400).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }
    fn trusted(key: &SigningKey) -> TrustedKeys {
        let public = key.verifying_key().to_bytes();
        TrustedKeys::from_json(&format!(
            r#"{{"keys":[{{"id":"{}","publicKey":"{}"}}]}}"#,
            key_id(&public),
            hex::encode(public)
        ))
        .unwrap()
    }
    fn licence(key: &SigningKey) -> Licence {
        Licence {
            licence_id: "L-1".into(),
            serial: 1,
            key_id: key_id(&key.verifying_key().to_bytes()),
            business_id: "b".into(),
            business_name: "Biz".into(),
            edition: "standard".into(),
            modules: vec![],
            limits: Limits::default(),
            installations: vec![],
            standing: Standing::Active,
            issued_on: "2026-01-01".into(),
            starts_on: "2026-01-01".into(),
            ends_on: Some("2026-12-31".into()),
            refresh_by: Some("2026-06-30".into()),
            grace_days: 10,
            online_every_days: None,
            message: String::new(),
        }
    }

    #[test]
    fn each_key_in_the_list_counts_and_no_other() {
        let list = |seeds: &[u8]| {
            let keys: Vec<_> = seeds
                .iter()
                .map(|seed| key(*seed).verifying_key().to_bytes())
                .map(|public| {
                    serde_json::json!({ "id": key_id(&public), "publicKey": hex::encode(public) })
                })
                .collect();
            TrustedKeys::from_json(&serde_json::json!({ "keys": keys }).to_string()).unwrap()
        };
        let both = list(&[1, 2]);
        for (seed, counts) in [(1, true), (2, true), (3, false)] {
            let text = sign_licence(&licence(&key(seed)), &key(seed));
            assert_eq!(verify_licence(&text, &both).is_ok(), counts, "key {seed}");
        }
    }

    #[test]
    fn the_keys_that_are_built_in_can_be_read() {
        let text = include_str!("../../../src-tauri/resources/trust/licence-keys.json");
        assert!(!TrustedKeys::from_json(text).unwrap().is_empty());
    }

    #[test]
    fn only_the_vendors_signature_counts() {
        let vendor = key(1);
        let text = sign_licence(&licence(&vendor), &vendor);
        assert_eq!(
            verify_licence(&text, &trusted(&vendor)),
            Ok(licence(&vendor))
        );
        // E-mail may wrap the text.
        let wrapped = text
            .as_bytes()
            .chunks(70)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("\r\n ");
        assert!(verify_licence(&wrapped, &trusted(&vendor)).is_ok());
        // People paste the whole message, not only the licence.
        let message = format!("Hello Asha. Here is your licence.\n\n{text}\n\nThank you. Derick");
        assert!(verify_licence(&message, &trusted(&vendor)).is_ok());
        // A forger can name the vendor's key but not sign with it.
        let forged = sign_licence(&licence(&vendor), &key(2));
        assert_eq!(
            verify_licence(&forged, &trusted(&vendor)),
            Err(LicenceError::NotGenuine)
        );
        assert_eq!(
            verify_licence(&text, &trusted(&key(2))),
            Err(LicenceError::NotGenuine)
        );
        assert_eq!(
            verify_licence(&text, &TrustedKeys::default()),
            Err(LicenceError::NotGenuine)
        );
        let body = text.split('.').nth(1).unwrap();
        let altered = hex::encode(
            String::from_utf8(hex::decode(body).unwrap())
                .unwrap()
                .replace("2026-12-31", "2099-12-31"),
        );
        assert_eq!(
            verify_licence(&text.replace(body, &altered), &trusted(&vendor)),
            Err(LicenceError::NotGenuine)
        );
        for broken in [
            "",
            "BML1",
            "BML1.zz.00",
            &text[..text.len() - 2],
            "BMR1.00.00",
        ] {
            assert_eq!(
                verify_licence(broken, &trusted(&vendor)),
                Err(LicenceError::Unreadable),
                "{broken:.20}"
            );
        }
    }

    #[test]
    fn states_follow_the_dates_in_the_licence() {
        let base = licence(&key(1));
        let on = |day: &str| state_on(&base, day, "d", "k").0;
        assert_eq!(on("2025-12-31"), State::NotStarted);
        assert_eq!(on("2026-01-01"), State::Valid);
        assert_eq!(on("2026-07-01"), State::RefreshDue);
        assert_eq!(on("2027-01-01"), State::Grace);
        assert_eq!(
            state_on(&base, "2027-01-10", "d", "k"),
            (State::Grace, Some("2027-01-10".into()))
        );
        assert_eq!(on("2027-01-11"), State::Expired);
        let forever = Licence {
            ends_on: None,
            refresh_by: None,
            ..base.clone()
        };
        assert_eq!(state_on(&forever, "2099-01-01", "d", "k").0, State::Valid);
        let bound = Licence {
            installations: vec![Installation {
                device_id: "d".into(),
                key_id: "k".into(),
            }],
            ..base.clone()
        };
        assert_eq!(state_on(&bound, "2026-02-01", "d", "k").0, State::Valid);
        assert_eq!(
            state_on(&bound, "2026-02-01", "d", "copied").0,
            State::OtherComputer
        );
        let stopped = Licence {
            standing: Standing::Revoked,
            ..base
        };
        assert_eq!(state_on(&stopped, "2026-02-01", "d", "k").0, State::Revoked);
    }

    #[test]
    fn dates_are_real_and_convert_both_ways() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2026-12-30"), Some(20_817));
        for day in [
            "1999-12-31",
            "2000-02-29",
            "2024-02-29",
            "2026-03-01",
            "2100-12-31",
        ] {
            assert_eq!(date(days(day).unwrap()), day);
        }
        for wrong in [
            "2026-02-29",
            "2026-13-01",
            "2026-1-1",
            "2026-00-10",
            "x",
            "2026/01/01",
            "2026-04-31",
        ] {
            assert_eq!(days(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_request_proves_its_sender_and_holds_no_records() {
        let device = key(7);
        let request = ActivationRequest {
            business_id: "b".into(),
            business_name: "Biz".into(),
            device_id: "d".into(),
            public_key: hex::encode(device.verifying_key().to_bytes()),
            app_version: "0.1.0".into(),
        };
        assert_eq!(
            read_request(&write_request(&request, &device)),
            Ok(request.clone())
        );
        assert_eq!(
            read_request(&write_request(&request, &key(8))),
            Err(LicenceError::NotGenuine)
        );
    }
}
