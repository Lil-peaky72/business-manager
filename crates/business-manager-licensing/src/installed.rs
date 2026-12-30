//! The licence held by one business database.

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::context::{self, Session};
use business_manager_operations::{OpsError, Result, audit};
use ed25519_dalek::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

use crate::{
    ActivationRequest, Licence, Limits, State, TrustedKeys, key_id, state_on, verify_licence,
    write_request,
};

const LATEST_SEEN: &str = "licence.latest_seen";
/// Seconds the program was open since the latest day last changed.
const OPEN_ON_DAY: &str = "licence.open_on_day";
/// 25 hours, so that a clock that is right always changes the date first.
const LONGER_THAN_A_DAY: u64 = 25 * 60 * 60;
/// The latest day the vendor's address answered with this business's licence.
const LAST_ONLINE: &str = "licence.last_online";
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
    /// The last day everyday work is open: the end of the licence and the days
    /// the vendor allowed after it. `None` for a licence without an end.
    pub closes_on: Option<String>,
    /// Everyday work is closed. Downloading every record, backup, restore and a
    /// new licence always work, and nothing is ever deleted.
    pub closed: bool,
    /// Working without a licence for now, until `closes_on`.
    pub trial: bool,
    /// What the vendor wrote to this customer.
    pub message: Option<String>,
    /// How to reach the vendor.
    pub contact: Option<String>,
    /// Approvals can be fetched, so nothing needs to be pasted.
    pub can_fetch: bool,
    /// The last day this computer may work without reaching the internet.
    /// `None` when the vendor did not ask for it.
    pub connect_by: Option<String>,
}

/// What everyone who opens the program is told about the licence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub closed: bool,
    pub closes_on: Option<String>,
    /// Counted to the last open day: 0 on that day.
    pub days_left: Option<i64>,
    /// Show it now: the last month has begun, or a trial starts today, and this
    /// person has not seen it today.
    pub show: bool,
    pub trial: bool,
    pub message: Option<String>,
    pub contact: Option<String>,
    /// Closed only until this computer reaches the internet once.
    pub needs_internet: bool,
    /// Set in the last days before that would happen.
    pub connect_by: Option<String>,
    pub connect_days_left: Option<i64>,
}

/// The owner is told every day during the last month.
const NOTICE_DAYS: i64 = 30;
/// A trial can be shorter than a month, so its notice starts later.
const TRIAL_NOTICE_DAYS: i64 = 7;
/// An online computer renews its days several times a day, so this is only seen
/// by one that has really been offline.
fn connect_notice_days(every: u32) -> i64 {
    i64::from(every / 2).min(7)
}
/// The first day a program that expects licences was opened here.
const TRIAL_FROM: &str = "licence.trial_from";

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
pub fn note_today(db: &mut Database, trusted: &TrustedKeys) -> Result<()> {
    note_use(db, trusted, Duration::ZERO)
}

/// Like [`note_today`], after the program was open for `open_for` since the last
/// note. No program can be open for more than a day on one date, so if it was,
/// the clock stands still or is put back again and again, and the day moves on
/// without it. None of this needs the internet.
pub fn note_use(db: &mut Database, trusted: &TrustedKeys, open_for: Duration) -> Result<()> {
    db.transaction(|tx| {
        // Counted from here and not from the business's first day, so a version
        // that begins to ask for licences does not close anyone at once.
        if !trusted.is_empty() {
            tx.execute(
                "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,date('now'),strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO NOTHING",
                [TRIAL_FROM],
            )?;
        }
        let moved_on = tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,date('now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at WHERE excluded.value>value",
            [LATEST_SEEN],
        )? > 0;
        if open_for.is_zero() && !moved_on {
            return Ok(());
        }
        let before = meta(tx, OPEN_ON_DAY)?.and_then(|v| v.parse().ok());
        let mut open = match moved_on {
            true => 0,
            false => before.unwrap_or(0_u64).saturating_add(open_for.as_secs()),
        };
        if open >= LONGER_THAN_A_DAY {
            open = 0;
            tx.execute(
                "UPDATE app_meta SET value=date(value,'+1 day'),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE key=?1",
                [LATEST_SEEN],
            )?;
        }
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            params![OPEN_ON_DAY, open.to_string()],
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

/// The licence in use. Its signature is checked on every read, because the
/// database could have been edited since it was imported.
pub(crate) fn genuine(
    connection: &Connection,
    business_id: &str,
    trusted: &TrustedKeys,
) -> rusqlite::Result<Option<Licence>> {
    Ok(current(connection, business_id)?
        .and_then(|text| verify_licence(&text, trusted).ok())
        .filter(|licence| licence.business_id == business_id))
}

fn is_closing(state: State) -> bool {
    matches!(state, State::Expired | State::Suspended | State::Revoked)
}

/// The state that decides whether work is open. Which computer this is does not
/// matter here: a business that had to replace a computer keeps working.
fn open_state(licence: &Licence, day: &str) -> State {
    let anywhere = Licence {
        installations: Vec::new(),
        ..licence.clone()
    };
    state_on(&anywhere, day, "", "").0
}

/// Today, or the latest day already seen here if the clock was set back.
pub(crate) fn trusted_day(connection: &Connection) -> rusqlite::Result<String> {
    let now = today(connection)?;
    Ok(match latest_seen(connection)? {
        Some(seen) => seen.max(now),
        None => now,
    })
}

/// How long everyday work stays open.
pub(crate) struct Opening {
    pub(crate) closed: bool,
    pub(crate) closes_on: Option<String>,
    pub(crate) trial: bool,
    /// The last day without internet, if the vendor asked for one.
    connect_by: Option<String>,
    /// Closed for that reason alone.
    needs_internet: bool,
}

/// Counted from the vendor's signed date or the last answer, whichever is later.
/// A text pasted by hand therefore also gives a customer without internet a
/// whole new period.
fn connect_by(
    connection: &Connection,
    licence: &Licence,
    trusted: &TrustedKeys,
) -> rusqlite::Result<Option<String>> {
    // Without an address nobody could ever fulfil it.
    let Some(every) = licence
        .online_every_days
        .filter(|_| trusted.address.is_some())
    else {
        return Ok(None);
    };
    let last = meta(connection, LAST_ONLINE)?.and_then(|day| crate::days(&day));
    let from = crate::days(&licence.issued_on).max(last);
    Ok(from.map(|from| crate::date(from + i64::from(every))))
}

pub(crate) fn opening(
    connection: &Connection,
    business_id: &str,
    licence: Option<&Licence>,
    trusted: &TrustedKeys,
    day: &str,
) -> rusqlite::Result<Opening> {
    if let Some(licence) = licence {
        let ended = is_closing(open_state(licence, day));
        let connect_by = connect_by(connection, licence, trusted)?.filter(|_| !ended);
        let needs_internet = connect_by.as_deref().is_some_and(|last| day > last);
        return Ok(Opening {
            closed: ended || needs_internet,
            closes_on: licence.closes_on(),
            trial: false,
            connect_by,
            needs_internet,
        });
    }
    let last = match trusted.trial_days {
        Some(length) if !trusted.is_empty() => {
            let from: String = connection.query_row(
                "SELECT max(COALESCE((SELECT value FROM app_meta WHERE key=?1),?3),date(created_at)) FROM business WHERE id=?2",
                [TRIAL_FROM, business_id, day],
                |row| row.get(0),
            )?;
            crate::days(&from).map(|from| crate::date(from + i64::from(length)))
        }
        _ => None,
    };
    Ok(Opening {
        closed: last.as_deref().is_some_and(|last| day > last),
        trial: last.is_some(),
        closes_on: last,
        connect_by: None,
        needs_internet: false,
    })
}

/// Whether everyday work is closed.
pub fn is_closed(db: &Database, trusted: &TrustedKeys) -> Result<bool> {
    Ok(closed_by(db, trusted)?.is_some())
}

/// Why everyday work is closed, if it is. The host asks before every such command.
pub fn closed_by(db: &Database, trusted: &TrustedKeys) -> Result<Option<OpsError>> {
    if trusted.is_empty() {
        return Ok(None);
    }
    Ok(db.read(|connection| {
        let Some(business) = business_id(connection)? else {
            return Ok(None);
        };
        let licence = genuine(connection, &business, trusted)?;
        let day = trusted_day(connection)?;
        let open = opening(connection, &business, licence.as_ref(), trusted, &day)?;
        Ok(match (open.closed, open.needs_internet) {
            (false, _) => None,
            (true, false) => Some(OpsError::LicenceEnded),
            (true, true) => Some(OpsError::NeedsInternet),
        })
    })?)
}

fn business_id(connection: &Connection) -> rusqlite::Result<Option<String>> {
    connection
        .query_row("SELECT id FROM business LIMIT 1", [], |row| row.get(0))
        .optional()
}

fn notice_key(user_id: &str) -> String {
    format!("licence.notice.{user_id}")
}

/// What to tell the person who just signed in.
pub fn notice(db: &Database, actor: &Actor, trusted: &TrustedKeys) -> Result<Notice> {
    context::read(db, actor, |session| {
        let connection = session.connection();
        let licence = genuine(connection, &session.business_id, trusted)?;
        let day = trusted_day(connection)?;
        let open = opening(
            connection,
            &session.business_id,
            licence.as_ref(),
            trusted,
            &day,
        )?;
        let days_left = days_between(&day, open.closes_on.as_deref());
        let seen_today: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM app_meta WHERE key=?1 AND value=?2)",
            [&notice_key(&session.user_id), &day],
            |row| row.get(0),
        )?;
        let from = if open.trial {
            TRIAL_NOTICE_DAYS
        } else {
            NOTICE_DAYS
        };
        let every = licence.as_ref().and_then(|l| l.online_every_days);
        let connect_days_left = days_between(&day, open.connect_by.as_deref())
            .filter(|left| every.is_some_and(|every| *left <= connect_notice_days(every)));
        // On the first day of a trial too, so that nobody is surprised by its end.
        let begins = open.trial && days_left == trusted.trial_days.map(i64::from);
        let ending = begins || days_left.is_some_and(|left| left <= from);
        Ok(Notice {
            show: !open.closed && !seen_today && (ending || connect_days_left.is_some()),
            needs_internet: open.needs_internet,
            connect_by: open.connect_by.filter(|_| connect_days_left.is_some()),
            connect_days_left,
            closed: open.closed,
            closes_on: open.closes_on,
            days_left,
            trial: open.trial,
            message: licence.map(|l| l.message).filter(|m| !m.is_empty()),
            contact: trusted.contact.clone(),
        })
    })
}

fn days_between(day: &str, until: Option<&str>) -> Option<i64> {
    Some(crate::days(until?)? - crate::days(day)?)
}

/// Remembers that this person saw the notice today, on this computer.
pub fn notice_seen(db: &mut Database, actor: &Actor) -> Result<()> {
    let user = context::read(db, actor, |session| Ok(session.user_id.clone()))?;
    db.transaction(|tx| {
        let day = trusted_day(tx)?;
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            [&notice_key(&user), &day],
        )?;
        Ok(())
    })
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
    let found = genuine(connection, &session.business_id, trusted)?;
    let open = opening(
        connection,
        &session.business_id,
        found.as_ref(),
        trusted,
        &day,
    )?;
    let (contact, can_fetch) = (trusted.contact.clone(), trusted.address.is_some());
    let Some(licence) = found else {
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
            days_left: days_between(&day, open.closes_on.as_deref()),
            clock_set_back,
            can_import: !trusted.is_empty(),
            closes_on: open.closes_on,
            closed: open.closed,
            trial: open.trial,
            message: None,
            contact,
            can_fetch,
            connect_by: None,
        });
    };
    let device_key_id = key_id(&device_key.verifying_key().to_bytes());
    let (state, state_until) = state_on(&licence, &day, &session.device_id, &device_key_id);
    let state = if open.needs_internet {
        State::NeedsInternet
    } else {
        state
    };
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
        days_left: days_between(&day, state_until.as_deref()),
        ends_on: licence.ends_on,
        state_until,
        clock_set_back,
        can_import: !trusted.is_empty(),
        closes_on: open.closes_on,
        closed: open.closed,
        trial: false,
        message: Some(licence.message).filter(|m| !m.is_empty()),
        contact,
        can_fetch,
        connect_by: open.connect_by,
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

/// Checks a licence for this business. `None` when it is not newer than the one
/// already here, so a revocation cannot be undone by importing an earlier text.
fn newer(
    connection: &Connection,
    business_id: &str,
    trusted: &TrustedKeys,
    text: &str,
) -> Result<Option<Licence>> {
    let licence =
        verify_licence(text, trusted).map_err(|e| OpsError::invalid("licence", e.to_string()))?;
    if licence.business_id != business_id {
        return Err(OpsError::invalid(
            "licence",
            "This licence was issued for a different business.",
        ));
    }
    let newest: Option<i64> = connection.query_row(
        "SELECT max(serial) FROM licence_file WHERE business_id=?1 AND licence_id=?2",
        params![business_id, licence.licence_id],
        |row| row.get(0),
    )?;
    Ok(newest
        .is_none_or(|newest| licence.serial > newest)
        .then_some(licence))
}

fn store(
    connection: &Connection,
    business_id: &str,
    licence: &Licence,
    text: &str,
    user_id: &str,
    now: &str,
) -> Result<()> {
    connection.execute(
        "INSERT INTO licence_file(id,business_id,licence_id,serial,content,imported_by,imported_at)
         VALUES (lower(hex(randomblob(16))),?1,?2,?3,?4,?5,?6)",
        params![
            business_id,
            licence.licence_id,
            licence.serial,
            text.trim(),
            user_id,
            now
        ],
    )?;
    // The vendor's signed date is the best evidence of today. It repairs a
    // computer whose clock once ran ahead and would otherwise stay closed.
    connection.execute(
        "UPDATE app_meta SET value=max(?2,date('now')) WHERE key=?1",
        [LATEST_SEEN, &licence.issued_on],
    )?;
    Ok(())
}

fn facts(licence: &Licence, by_itself: bool) -> serde_json::Value {
    json!({"licence": licence.licence_id, "serial": licence.serial, "edition": licence.edition,
        "ends": licence.ends_on, "standing": licence.standing, "receivedByItself": by_itself})
}

/// Stores a licence text the owner pasted.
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
        let connection = session.connection();
        let licence = newer(connection, &session.business_id, trusted, text)?.ok_or_else(|| {
            OpsError::conflict("This licence, or a newer copy of it, was already imported.")
        })?;
        store(
            connection,
            &session.business_id,
            &licence,
            text,
            &session.user_id,
            &session.now,
        )?;
        session.audit_event(
            "licence.imported",
            "licence",
            Some(&licence.licence_id),
            Some(facts(&licence, false)),
        )?;
        load(session, trusted, device_key)
    })
}

/// The file to look for at the vendor's address, once there is a business.
pub fn parcel_name(db: &Database) -> Result<Option<String>> {
    Ok(db
        .read(business_id)?
        .map(|business| crate::parcel::name(&business)))
}

/// What this computer remembers about the licence outside the records, so an
/// older backup cannot bring back a licence that has since been paused, a trial
/// that has run out, or an earlier day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub business_id: String,
    trial_from: Option<String>,
    latest_seen: Option<String>,
    licence: Option<String>,
    #[serde(default)]
    last_online: Option<String>,
}

pub(crate) fn meta(connection: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    connection
        .query_row("SELECT value FROM app_meta WHERE key=?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

/// `None` before there is a business, and while this build asks for no licence.
pub fn memory(db: &Database, trusted: &TrustedKeys) -> Result<Option<Memory>> {
    if trusted.is_empty() {
        return Ok(None);
    }
    Ok(db.read(|connection| {
        let Some(business_id) = business_id(connection)? else {
            return Ok(None);
        };
        Ok(Some(Memory {
            trial_from: meta(connection, TRIAL_FROM)?,
            latest_seen: meta(connection, LATEST_SEEN)?,
            last_online: meta(connection, LAST_ONLINE)?,
            licence: current(connection, &business_id)?,
            business_id,
        }))
    })?)
}

/// Brings back what this computer remembers after records were put in place.
/// Only a licence that the vendor signed, and that is newer, is taken.
pub fn recall(db: &mut Database, trusted: &TrustedKeys, known: &[Memory]) -> Result<()> {
    if trusted.is_empty() {
        return Ok(());
    }
    // Not something a person did, and it must also work while this computer is
    // still catching up after a restore, so no event is recorded.
    db.replicate(|tx| {
        let Some(business) = business_id(tx)? else {
            return Ok(());
        };
        let Some(memory) = known.iter().find(|m| m.business_id == business) else {
            return Ok(());
        };
        for (key, value, earliest) in [
            (TRIAL_FROM, &memory.trial_from, true),
            (LATEST_SEEN, &memory.latest_seen, false),
            (LAST_ONLINE, &memory.last_online, false),
        ] {
            if let Some(value) = value.as_ref().filter(|v| crate::days(v).is_some()) {
                tx.execute(
                    "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                     ON CONFLICT(key) DO UPDATE SET value=CASE WHEN ?3 THEN min(value,excluded.value) ELSE max(value,excluded.value) END",
                    params![key, value, earliest],
                )?;
            }
        }
        let Some(text) = &memory.licence else {
            return Ok(());
        };
        let Ok(Some(licence)) = newer(tx, &business, trusted, text) else {
            return Ok(());
        };
        let held = genuine(tx, &business, trusted)?;
        if held.is_some_and(|held| held.issued_on > licence.issued_on) {
            return Ok(());
        }
        let (owner, now): (String, String) = tx.query_row(
            "SELECT owner_user_id,strftime('%Y-%m-%dT%H:%M:%fZ','now') FROM business WHERE id=?1",
            [&business],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        tx.execute(
            "INSERT INTO licence_file(id,business_id,licence_id,serial,content,imported_by,imported_at)
             VALUES (lower(hex(randomblob(16))),?1,?2,?3,?4,?5,?6)",
            params![business, licence.licence_id, licence.serial, text.trim(), owner, now],
        )?;
        Ok(())
    })
}

/// The vendor's address answered with a genuine licence for this business.
fn note_online(connection: &Connection) -> Result<()> {
    let day = trusted_day(connection)?;
    connection.execute(
        "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
        [LAST_ONLINE, &day],
    )?;
    Ok(())
}

/// Stores a licence that was fetched, with nobody signed in. Answers whether it
/// changed anything. Only the vendor's signature gives it weight.
pub fn receive(db: &mut Database, trusted: &TrustedKeys, content: &[u8]) -> Result<bool> {
    db.transaction(|tx| {
        let Some(business) = business_id(tx)? else {
            return Ok(false);
        };
        let text = crate::parcel::read(&business, content).ok_or_else(|| {
            OpsError::invalid("licence", "What was found there is not a licence.")
        })?;
        let Some(licence) = newer(tx, &business, trusted, &text)? else {
            note_online(tx)?;
            return Ok(false);
        };
        let (owner, device, branch, now): (String, String, String, String) = tx.query_row(
            "SELECT b.owner_user_id,d.id,d.branch_id,strftime('%Y-%m-%dT%H:%M:%fZ','now')
             FROM business b JOIN device d ON d.business_id=b.id AND d.status='active'
             WHERE b.id=?1 ORDER BY d.id IS NOT (SELECT device_id FROM sync_connection WHERE id=1),d.created_at LIMIT 1",
            [&business],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        store(tx, &business, &licence, &text, &owner, &now)?;
        note_online(tx)?;
        let id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
        audit::append(
            tx,
            &audit::Entry {
                id: &id,
                business_id: &business,
                branch_id: Some(&branch),
                device_id: &device,
                actor_user_id: &owner,
                action: "licence.received",
                entity_type: "licence",
                entity_id: Some(&licence.licence_id),
                occurred_at: &now,
                reason: None,
                before_json: None,
                after_json: Some(facts(&licence, true).to_string()),
            },
        )?;
        Ok(true)
    })
}
