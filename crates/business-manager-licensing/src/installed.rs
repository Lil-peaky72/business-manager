//! The licence held by one business database.

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::context::{self, Session};
use business_manager_operations::{OpsError, Result};
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::json;

use crate::{
    ActivationRequest, Licence, Limits, State, TrustedKeys, key_id, state_on, verify_licence,
    write_request,
};

const LATEST_SEEN: &str = "licence.latest_seen";
/// A clock may be corrected by a day without comment.
const CLOCK_TOLERANCE_DAYS: i64 = 1;

/// What is in use now, to compare with the limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub branches: i64,
    pub computers: i64,
    pub users: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceStatus {
    pub state: State,
    pub licence_id: Option<String>,
    pub edition: Option<String>,
    pub modules: Vec<String>,
    pub limits: Option<Limits>,
    pub usage: Usage,
    /// Limits that are passed: `branches`, `computers` or `users`.
    pub over_limit: Vec<&'static str>,
    pub ends_on: Option<String>,
    /// The last day of the present state, when it will change by itself.
    pub state_until: Option<String>,
    pub days_left: Option<i64>,
    /// The computer's clock is earlier than a time already seen here.
    pub clock_set_back: bool,
    /// This build trusts no vendor key yet, so no licence can be imported.
    pub can_import: bool,
    /// Always `false` until the owner approves a policy (D-17, D-18). Reading,
    /// export, backup and restore stay available whatever the policy.
    pub limits_work: bool,
}

fn today(connection: &Connection) -> rusqlite::Result<String> {
    connection.query_row("SELECT date('now')", [], |row| row.get(0))
}

fn latest_seen(connection: &Connection) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [LATEST_SEEN],
            |row| row.get(0),
        )
        .optional()
}

/// Remembers the latest day this computer has seen, so setting the clock back
/// does not lengthen a licence. The host calls it when the program starts.
pub fn note_today(db: &mut Database) -> Result<()> {
    db.transaction(|tx| {
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,date('now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at WHERE excluded.value>value",
            [LATEST_SEEN],
        )?;
        Ok(())
    })
}

/// The newest licence text, by serial.
fn current(connection: &Connection, business_id: &str) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT content FROM licence_file WHERE business_id=?1 ORDER BY rowid DESC LIMIT 1",
            [business_id],
            |row| row.get(0),
        )
        .optional()
}

fn owner_only(session: &Session<'_>) -> Result<()> {
    if session.is_owner {
        Ok(())
    } else {
        Err(OpsError::Denied {
            permission: "owner".to_owned(),
            message: "Only the owner can manage the licence.".to_owned(),
        })
    }
}

fn load(
    session: &Session<'_>,
    trusted: &TrustedKeys,
    device_key: &SigningKey,
) -> Result<LicenceStatus> {
    let connection = session.connection();
    let count = |sql: &str| connection.query_row(sql, [&session.business_id], |row| row.get(0));
    let usage = Usage {
        branches: count("SELECT count(*) FROM branch WHERE business_id=?1 AND is_active=1")?,
        computers: count("SELECT count(*) FROM device WHERE business_id=?1 AND status='active'")?,
        users: count("SELECT count(*) FROM app_user WHERE business_id=?1 AND status='active'")?,
    };
    let now = today(connection)?;
    let seen = latest_seen(connection)?.unwrap_or_else(|| now.clone());
    let clock_set_back = crate::days(&seen)
        .zip(crate::days(&now))
        .is_some_and(|(seen, now)| seen - now > CLOCK_TOLERANCE_DAYS);
    let day = now.max(seen);
    // Checked again on every read: the file could have been edited since.
    let licence: Option<Licence> = current(connection, &session.business_id)?
        .and_then(|text| verify_licence(&text, trusted).ok())
        .filter(|licence| licence.business_id == session.business_id);
    let Some(licence) = licence else {
        return Ok(LicenceStatus {
            state: State::None,
            licence_id: None,
            edition: None,
            modules: Vec::new(),
            limits: None,
            usage,
            over_limit: Vec::new(),
            ends_on: None,
            state_until: None,
            days_left: None,
            clock_set_back,
            can_import: !trusted.is_empty(),
            limits_work: false,
        });
    };
    let device_key_id = key_id(&device_key.verifying_key().to_bytes());
    let (state, state_until) = state_on(&licence, &day, &session.device_id, &device_key_id);
    let over = |limit: Option<u32>, used: i64| limit.is_some_and(|limit| used > i64::from(limit));
    let over_limit = [
        ("branches", over(licence.limits.branches, usage.branches)),
        ("computers", over(licence.limits.computers, usage.computers)),
        ("users", over(licence.limits.users, usage.users)),
    ]
    .into_iter()
    .filter_map(|(name, over)| over.then_some(name))
    .collect();
    Ok(LicenceStatus {
        state,
        licence_id: Some(licence.licence_id),
        edition: Some(licence.edition),
        modules: licence.modules,
        limits: Some(licence.limits),
        usage,
        over_limit,
        days_left: state_until
            .as_deref()
            .and_then(crate::days)
            .zip(crate::days(&day))
            .map(|(until, now)| until - now),
        ends_on: licence.ends_on,
        state_until,
        clock_set_back,
        can_import: !trusted.is_empty(),
        limits_work: false,
    })
}

pub fn licence_status(
    db: &Database,
    actor: &Actor,
    trusted: &TrustedKeys,
    device_key: &SigningKey,
) -> Result<LicenceStatus> {
    context::read(db, actor, |session| {
        owner_only(session)?;
        load(session, trusted, device_key)
    })
}

/// Text for the owner to send to the vendor by any means.
pub fn activation_request(
    db: &Database,
    actor: &Actor,
    device_key: &SigningKey,
    app_version: &str,
) -> Result<String> {
    context::read(db, actor, |session| {
        owner_only(session)?;
        let business_name = session.connection().query_row(
            "SELECT name FROM business WHERE id=?1",
            [&session.business_id],
            |row| row.get(0),
        )?;
        Ok(write_request(
            &ActivationRequest {
                business_id: session.business_id.clone(),
                business_name,
                device_id: session.device_id.clone(),
                public_key: hex::encode(device_key.verifying_key().to_bytes()),
                app_version: app_version.to_owned(),
            },
            device_key,
        ))
    })
}

/// Stores a licence the vendor sent. Older copies of the same licence are refused,
/// so a revocation cannot be undone by importing an earlier text.
pub fn import_licence(
    db: &mut Database,
    actor: &Actor,
    trusted: &TrustedKeys,
    device_key: &SigningKey,
    text: &str,
) -> Result<LicenceStatus> {
    context::write(db, actor, "Import licence", |session| {
        owner_only(session)?;
        if trusted.is_empty() {
            return Err(OpsError::conflict(
                "This version cannot check licences yet. Install the released version.",
            ));
        }
        let licence = verify_licence(text, trusted)
            .map_err(|e| OpsError::invalid("licence", e.to_string()))?;
        if licence.business_id != session.business_id {
            return Err(OpsError::invalid(
                "licence",
                "This licence was issued for a different business.",
            ));
        }
        let newest: Option<i64> = session.connection().query_row(
            "SELECT max(serial) FROM licence_file WHERE business_id=?1 AND licence_id=?2",
            params![session.business_id, licence.licence_id],
            |row| row.get(0),
        )?;
        if newest.is_some_and(|newest| licence.serial <= newest) {
            return Err(OpsError::conflict(
                "This licence, or a newer copy of it, was already imported.",
            ));
        }
        session.connection().execute(
            "INSERT INTO licence_file(id,business_id,licence_id,serial,content,imported_by,imported_at)
             VALUES (lower(hex(randomblob(16))),?1,?2,?3,?4,?5,?6)",
            params![session.business_id, licence.licence_id, licence.serial, text.trim(), session.user_id, session.now],
        )?;
        session.audit_event(
            "licence.imported",
            "licence",
            Some(&licence.licence_id),
            Some(json!({"licence": licence.licence_id, "serial": licence.serial, "edition": licence.edition,
                "ends": licence.ends_on, "standing": licence.standing})),
        )?;
        load(session, trusted, device_key)
    })
}
