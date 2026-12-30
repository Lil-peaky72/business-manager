//! Tells the vendor that a business uses the program: when it starts, when its
//! trial ends, and once a week while it is in use.
//!
//! A notice names the business, this computer and the program's version, and
//! brings the request that the vendor needs to approve them. It never holds a
//! record, an amount or a person's name. The customer is told about it when the
//! business is set up, and on the licence page.

use business_manager_db::Database;
use business_manager_operations::Result;
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::installed::{genuine, meta, opening, trusted_day};
use crate::{ActivationRequest, TrustedKeys, days, write_request};

const TOLD: &str = "vendor.told";
const EVERY_DAYS: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Started,
    TrialEnded,
    InUse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageNotice {
    pub kind: Kind,
    pub title: String,
    pub text: String,
}

/// The day of each notice that arrived.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Told {
    started: Option<String>,
    trial_ended: Option<String>,
    latest: Option<String>,
}

fn told(connection: &Connection) -> rusqlite::Result<Told> {
    Ok(meta(connection, TOLD)?
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

/// The one notice to send now, if any.
pub fn due(
    db: &Database,
    trusted: &TrustedKeys,
    device_key: &SigningKey,
    app_version: &str,
) -> Result<Option<UsageNotice>> {
    Ok(db.read(|connection| {
        let Some((business_id, name)) = connection
            .query_row("SELECT id,name FROM business LIMIT 1", [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .optional()?
        else {
            return Ok(None);
        };
        let licence = genuine(connection, &business_id, trusted)?;
        let day = trusted_day(connection)?;
        let open = opening(connection, &business_id, licence.as_ref(), trusted, &day)?;
        let told = told(connection)?;
        let rested = told
            .latest
            .as_deref()
            .and_then(days)
            .zip(days(&day))
            .is_none_or(|(last, now)| now - last >= EVERY_DAYS);
        let kind = if told.started.is_none() {
            Kind::Started
        } else if open.trial && open.closed && told.trial_ended.is_none() {
            Kind::TrialEnded
        } else if !open.closed && rested {
            Kind::InUse
        } else {
            return Ok(None);
        };
        // The same computer that the licence request names.
        let device_id: String = connection.query_row(
            "SELECT d.id FROM device d JOIN branch b ON b.business_id=d.business_id AND b.id=d.branch_id
             WHERE d.business_id=?1 AND d.status='active' AND b.is_active=1
             ORDER BY d.id IS NOT (SELECT device_id FROM sync_connection WHERE id=1),
                      CASE WHEN b.code='MAIN' THEN 0 ELSE 1 END, b.id LIMIT 1",
            [&business_id],
            |row| row.get(0),
        )?;
        let title = match kind {
            Kind::Started => format!("Started: {name}"),
            Kind::TrialEnded => format!("Trial ended: {name}"),
            Kind::InUse => format!("Still in use: {name}"),
        };
        let until = open.closes_on.as_deref();
        let state = match (open.trial, open.closed, until) {
            (true, false, Some(last)) => format!("On trial until {last}."),
            (true, true, _) => "It is closed until you approve it.".to_owned(),
            (false, false, Some(last)) => format!("Licensed until {last}."),
            (false, true, _) => "It is closed.".to_owned(),
            (_, false, None) => "It has no end date.".to_owned(),
        };
        let computer = device_id.get(..8).unwrap_or(&device_id);
        let mut text = format!("{state}\nVersion {app_version}, computer {computer}.");
        if licence.is_none() && kind != Kind::InUse {
            let request = write_request(
                &ActivationRequest {
                    business_id,
                    business_name: name,
                    device_id,
                    public_key: hex::encode(device_key.verifying_key().to_bytes()),
                    app_version: app_version.to_owned(),
                },
                device_key,
            );
            text.push_str(
                "\n\nTo approve it, paste this under Approve a request in your Licence Manager:\n",
            );
            text.push_str(&request);
        }
        Ok(Some(UsageNotice { kind, title, text }))
    })?)
}

/// Remembers that a notice arrived, so it is not sent twice.
pub fn arrived(db: &mut Database, kind: Kind) -> Result<()> {
    db.transaction(|tx| {
        let day = trusted_day(tx)?;
        let mut told = told(tx)?;
        match kind {
            Kind::Started => told.started = Some(day.clone()),
            Kind::TrialEnded => told.trial_ended = Some(day.clone()),
            Kind::InUse => {}
        }
        told.latest = Some(day);
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            params![TOLD, serde_json::to_string(&told).expect("plain data serialises")],
        )?;
        Ok(())
    })
}
