//! Sending queued events, receiving shared records, and conflicts.

use bm_core::actor::Actor;
use business_manager_db::{Database, outbox};
use business_manager_operations::OpsError;
use business_manager_operations::context::{self, Scope};
use ed25519_dalek::VerifyingKey;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::Client;
use crate::wire::{WireEvent, sha256_hex};
use crate::{Result, Store, SyncError, random_hex};

const BATCH_EVENTS: usize = 50;
const BATCH_BYTES: usize = 4 * 1024 * 1024;
const FEED_PAGE: usize = 200;
const BASE_WAIT_SECONDS: i64 = 5;
const MAX_WAIT_SECONDS: i64 = 15 * 60;
/// How often to look for other computers' changes when there is nothing to send.
const PULL_EVERY_SECONDS: i64 = 60;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ','now')";

pub(crate) struct Link {
    pub business_id: String,
    pub device_id: String,
    pub epoch: i64,
    pub status: String,
    pub trusted: VerifyingKey,
}

pub(crate) fn link(db: &Database) -> Result<Link> {
    let row: Option<(String, String, i64, String, Vec<u8>)> = db.read(|c| {
        c.query_row(
            "SELECT business_id,device_id,epoch,status,server_key FROM sync_connection WHERE id=1",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
    })?;
    let (business_id, device_id, epoch, status, key) = row.ok_or(SyncError::NotConnected)?;
    let trusted = <[u8; 32]>::try_from(key.as_slice())
        .ok()
        .and_then(|k| VerifyingKey::from_bytes(&k).ok())
        .ok_or(SyncError::Untrusted)?;
    Ok(Link {
        business_id,
        device_id,
        epoch,
        status,
        trusted,
    })
}

// Sending ------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Verdict {
    event_id: String,
    /// `accepted`, `accepted_with_exception`, `duplicate`, `waiting` or `quarantined`.
    result: String,
    /// With `waiting`: the number the service needs first.
    expected_seq: Option<i64>,
    /// With `accepted_with_exception`: what needs a person.
    exceptions: Option<Vec<Value>>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Verdicts {
    results: Vec<Verdict>,
}

/// The next events in order, starting at `from`.
pub(crate) fn batch(
    connection: &Connection,
    link: &Link,
    epoch: i64,
    from: i64,
) -> rusqlite::Result<Vec<WireEvent>> {
    let mut statement = connection.prepare(
        "SELECT event_id,stream_id,epoch,seq,event_type,schema_version,created_at,payload_json,lower(hex(payload_hash))
         FROM outbox WHERE business_id=?1 AND stream_id=?2 AND epoch=?3 AND seq>=?4 ORDER BY seq LIMIT ?5",
    )?;
    let mut rows = statement.query(params![
        link.business_id,
        link.device_id,
        epoch,
        from,
        BATCH_EVENTS as i64
    ])?;
    let mut events: Vec<WireEvent> = Vec::new();
    let mut size = 0;
    while let Some(row) = rows.next()? {
        let payload: String = row.get(7)?;
        size += payload.len();
        if size > BATCH_BYTES && !events.is_empty() {
            break;
        }
        events.push(WireEvent {
            event_id: row.get(0)?,
            stream_id: row.get(1)?,
            epoch: row.get(2)?,
            seq: row.get(3)?,
            event_type: row.get(4)?,
            schema_version: row.get(5)?,
            occurred_at: row.get(6)?,
            payload,
            payload_hash: row.get(8)?,
            signature: String::new(),
        });
    }
    Ok(events)
}

fn set_state(
    connection: &Connection,
    event_id: &str,
    state: &str,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE outbox SET state=?2,last_error=?3,next_attempt_at=NULL WHERE event_id=?1 AND state<>'synced'",
        params![event_id, state, error],
    )?;
    Ok(())
}

fn hold(
    connection: &Connection,
    id: &str,
    business_id: &str,
    kind: &str,
    detail: &Value,
) -> rusqlite::Result<bool> {
    Ok(connection.execute(
        &format!(
            "INSERT INTO sync_exception(event_id,business_id,kind,detail,created_at) VALUES (?1,?2,?3,?4,{NOW})
             ON CONFLICT(event_id) DO UPDATE SET state='open',resolved_at=NULL,detail=excluded.detail
             WHERE kind IN ('cannot_apply','waiting_for_record')"
        ),
        params![id, business_id, kind, detail.to_string()],
    )? > 0)
}

/// Sends every event of an epoch the service does not have yet.
pub(crate) fn push(
    store: &impl Store,
    client: &Client,
    link: &Link,
    epoch: i64,
    outcome: &mut Outcome,
) -> Result<()> {
    // Whatever was on its way when the program stopped is unknown, so it is sent
    // again; the service recognises what it already has.
    let mut from: i64 = store.with(|db| {
        db.transaction(|tx| -> Result<i64> {
            tx.execute("UPDATE outbox SET state='pending' WHERE state='sending'", [])?;
            Ok(tx.query_row(
                "SELECT COALESCE(min(seq),0) FROM outbox WHERE business_id=?1 AND stream_id=?2 AND epoch=?3 AND state<>'synced'",
                params![link.business_id, link.device_id, epoch],
                |row| row.get(0),
            )?)
        })
    })?;
    if from == 0 {
        return Ok(());
    }
    let mut rewound = false;
    loop {
        let events = store.with(|db| {
            db.transaction(|tx| -> Result<Vec<WireEvent>> {
                let events = batch(tx, link, epoch, from)?;
                for event in &events {
                    tx.execute(
                        "UPDATE outbox SET state='sending',attempts=attempts+1 WHERE event_id=?1 AND state<>'synced'",
                        [&event.event_id],
                    )?;
                }
                Ok(events)
            })
        })?;
        let Some(last) = events.last().map(|e| e.seq) else {
            return Ok(());
        };
        let signed: Vec<WireEvent> = events
            .into_iter()
            .map(|event| event.sign(&link.business_id, client.key()))
            .collect();
        let signed_len = signed.len() as i64;
        let sent: Result<Verdicts> = client.call(
            "POST",
            "/v1/events",
            &link.device_id,
            &json!({ "events": signed }),
            &link.trusted,
        );
        let verdicts = match sent {
            Ok(verdicts) => verdicts.results,
            Err(error) => {
                store.with(|db| later(db, &error))?;
                return Err(error);
            }
        };
        // The service may answer only the first part of a long batch.
        let answered = verdicts.len() as i64;
        let first = last + 1 - signed_len;
        let mut expected = None;
        let mut stuck = false;
        store.with(|db| {
            db.transaction(|tx| -> Result<()> {
                for verdict in &verdicts {
                    match verdict.result.as_str() {
                        "accepted" | "duplicate" | "accepted_with_exception" => {
                            tx.execute(
                                "UPDATE outbox SET state='synced',last_error=NULL,next_attempt_at=NULL WHERE event_id=?1",
                                [&verdict.event_id],
                            )?;
                            outcome.sent += 1;
                            for (index, exception) in verdict.exceptions.iter().flatten().enumerate() {
                                let kind = exception["kind"].as_str().unwrap_or("review");
                                let id = if index == 0 {
                                    verdict.event_id.clone()
                                } else {
                                    format!("{}:{index}", verdict.event_id)
                                };
                                outcome.conflicts += usize::from(hold(tx, &id, &link.business_id, kind, exception)?);
                            }
                        }
                        "waiting" => {
                            set_state(tx, &verdict.event_id, "pending", None)?;
                            expected = expected.or(verdict.expected_seq);
                        }
                        _ => {
                            stuck = true;
                            set_state(tx, &verdict.event_id, "quarantined", verdict.reason.as_deref())?;
                        }
                    }
                }
                Ok(())
            })
        })?;
        if stuck {
            return Err(SyncError::Refused {
                code: "quarantined".into(),
                message: "The service set some records aside. They are kept here; contact support."
                    .into(),
            });
        }
        match expected {
            // The service lacks something sent earlier, for example after its own
            // restore. Send again from there, once.
            Some(seq) if !rewound && seq < last => {
                rewound = true;
                from = seq;
            }
            Some(_) => {
                return Err(SyncError::Refused {
                    code: "gap".into(),
                    message: "The service is missing earlier records from this computer.".into(),
                });
            }
            None if answered == 0 => return Err(SyncError::Offline("nothing was answered".into())),
            None => from = (first + answered).min(last + 1),
        }
    }
}

/// Remembers a failure and when to try again: later each time, with some
/// randomness so many computers do not return at the same moment.
fn later(db: &mut Database, error: &SyncError) -> Result<()> {
    let jitter = i64::from_str_radix(&random_hex(2)?, 16).unwrap_or(0) % 1000;
    db.transaction(|tx| {
        let attempts: i64 = tx.query_row(
            "SELECT COALESCE(max(attempts),1) FROM outbox WHERE state='sending'",
            [],
            |row| row.get(0),
        )?;
        let wait = (BASE_WAIT_SECONDS << (attempts - 1).clamp(0, 10)).min(MAX_WAIT_SECONDS);
        let wait = wait + wait * jitter / 4000;
        tx.execute(
            "UPDATE outbox SET state='pending',last_error=?1,
                 next_attempt_at=strftime('%Y-%m-%dT%H:%M:%fZ','now','+'||?2||' seconds') WHERE state='sending'",
            params![error.to_string(), wait],
        )?;
        tx.execute(
            "UPDATE sync_connection SET last_error=?1,status=CASE WHEN ?2 THEN 'revoked' ELSE status END WHERE id=1",
            params![error.to_string(), matches!(error, SyncError::Refused { code, .. } if code == "device_revoked")],
        )?;
        Ok(())
    })
}

// Receiving --------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SharedEvent {
    pub position: i64,
    pub event_id: String,
    pub stream_id: String,
    pub epoch: i64,
    pub seq: i64,
    /// A person decided this version, so it replaces whatever is here.
    #[serde(default)]
    pub decided: bool,
    pub payload: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedPage {
    events: Vec<SharedEvent>,
    position: i64,
    more: bool,
}

pub(crate) struct Shared {
    pub events: Vec<SharedEvent>,
    pub position: i64,
}

fn feed(client: &Client, device_id: &str, trusted: &VerifyingKey, after: i64) -> Result<FeedPage> {
    client.call(
        "GET",
        &format!("/v1/feed?after={after}&limit={FEED_PAGE}"),
        device_id,
        &(),
        trusted,
    )
}

/// Everything shared so far, for a computer that is joining.
pub(crate) fn fetch_shared(
    client: &Client,
    device_id: &str,
    trusted: &VerifyingKey,
) -> Result<Shared> {
    let mut shared = Shared {
        events: Vec::new(),
        position: 0,
    };
    loop {
        let page = feed(client, device_id, trusted, shared.position)?;
        shared.position = page.position;
        shared.events.extend(page.events);
        if !page.more {
            return Ok(shared);
        }
    }
}

pub(crate) fn save_cursor(
    connection: &Connection,
    business_id: &str,
    position: i64,
) -> rusqlite::Result<()> {
    connection.execute(
        &format!(
            "INSERT INTO sync_cursor(business_id,stream_id,last_position,updated_at) VALUES (?1,'feed',?2,{NOW})
             ON CONFLICT(business_id,stream_id) DO UPDATE SET last_position=max(last_position,?2),updated_at={NOW}"
        ),
        params![business_id, position],
    )?;
    Ok(())
}

/// Whether the copy here should give way to the one received.
fn should_replace(connection: &Connection, table: &str, row: &Value) -> rusqlite::Result<bool> {
    let (Some(incoming), Some(id)) = (row["version"].as_i64(), row["id"].as_str()) else {
        return Ok(true);
    };
    let here: Option<i64> = connection
        .query_row(
            &format!("SELECT version FROM {table} WHERE id=?1"),
            [id],
            |row| row.get(0),
        )
        .optional()?;
    // An equal version is this same edit, or one the service will decide about.
    Ok(here.is_none_or(|here| incoming > here))
}

/// Applies one event's shared rows. A row that cannot be stored here, for
/// example because its name is taken by a record not sent yet, is held for a
/// person instead of stopping everything behind it.
pub(crate) fn apply_shared(
    connection: &Connection,
    business_id: &str,
    event: &SharedEvent,
) -> Result<usize> {
    let known: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM inbox WHERE event_id=?1)",
        [&event.event_id],
        |row| row.get(0),
    )?;
    if known {
        return Ok(0);
    }
    let mut held = 0;
    for (index, entry) in event.payload["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let table = entry["t"].as_str().unwrap_or_default();
        if !outbox::SHARED_TABLES.contains(&table) {
            return Err(SyncError::Untrusted);
        }
        if event.decided || should_replace(connection, table, &entry["r"])? {
            held += usize::from(!try_row(
                connection,
                business_id,
                &format!("{}:{index}", event.event_id),
                entry,
            )?);
        }
    }
    if event.payload["sets"].is_object() {
        outbox::apply_payload(connection, &json!({ "sets": event.payload["sets"] }))?;
    }
    connection.execute(
        &format!(
            "INSERT INTO inbox(event_id,business_id,origin_stream,epoch,seq,payload_hash,applied_at) VALUES (?1,?2,?3,?4,?5,?6,{NOW})"
        ),
        params![
            event.event_id,
            business_id,
            event.stream_id,
            event.epoch,
            event.seq,
            hex::decode(sha256_hex(event.payload.to_string().as_bytes())).unwrap_or_default()
        ],
    )?;
    Ok(held)
}

/// `false` when the row was held instead.
fn try_row(connection: &Connection, business_id: &str, id: &str, entry: &Value) -> Result<bool> {
    connection.execute_batch("SAVEPOINT one_row")?;
    let table = entry["t"].as_str().unwrap_or_default();
    let applied = match entry["r"].as_object() {
        Some(row) => outbox::apply_row(connection, table, row),
        None => return Err(SyncError::Untrusted),
    };
    match applied {
        Ok(()) => {
            connection.execute_batch("RELEASE one_row")?;
            Ok(true)
        }
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            connection.execute_batch("ROLLBACK TO one_row; RELEASE one_row")?;
            hold(
                connection,
                id,
                business_id,
                "cannot_apply",
                &json!({"kind": "cannot_apply", "table": table, "theirs": entry["r"], "entry": entry}),
            )?;
            Ok(false)
        }
        // A column this version does not know: update the program first.
        Err(error) => Err(error.into()),
    }
}

/// Tries rows that could not be stored earlier; the clash may be gone.
fn retry_held(connection: &Connection, business_id: &str) -> Result<()> {
    let held: Vec<(String, String)> = {
        let mut statement = connection.prepare(
            "SELECT event_id,detail FROM sync_exception WHERE business_id=?1 AND kind IN ('cannot_apply','waiting_for_record') AND state='open' ORDER BY rowid",
        )?;
        let rows = statement.query_map([business_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, detail) in held {
        let detail: Value = serde_json::from_str(&detail).unwrap_or_default();
        let entry = &detail["entry"];
        let done = !should_replace(
            connection,
            entry["t"].as_str().unwrap_or_default(),
            &entry["r"],
        )? || try_row(connection, business_id, &id, entry)?;
        if done {
            connection.execute(
                &format!(
                    "UPDATE sync_exception SET state='resolved',resolved_at={NOW} WHERE event_id=?1"
                ),
                [&id],
            )?;
        }
    }
    Ok(())
}

/// Rows whose parent was held must wait with it, or none of the page could be
/// saved. They are stored by themselves once the parent is.
pub(crate) fn hold_orphans(connection: &Connection, business_id: &str) -> Result<()> {
    loop {
        let mut orphans: Vec<(&str, i64)> = Vec::new();
        for table in outbox::SHARED_TABLES {
            let mut statement = connection.prepare(&format!(
                "SELECT DISTINCT rowid FROM pragma_foreign_key_check('{table}')"
            ))?;
            let rows = statement.query_map([], |row| row.get(0))?;
            for rowid in rows {
                orphans.push((table, rowid?));
            }
        }
        if orphans.is_empty() {
            return Ok(());
        }
        for (table, rowid) in orphans {
            let Some(entry) = outbox::row_by_id(connection, table, rowid)? else {
                continue;
            };
            let id = format!("{table}:{}", entry["r"]["id"].as_str().unwrap_or_default());
            hold(
                connection,
                &id,
                business_id,
                "waiting_for_record",
                &json!({"kind": "waiting_for_record", "table": table, "entry": entry}),
            )?;
            connection.execute(&format!("DELETE FROM {table} WHERE rowid=?1"), [rowid])?;
        }
    }
}

pub(crate) fn pull(
    store: &impl Store,
    client: &Client,
    link: &Link,
    outcome: &mut Outcome,
) -> Result<()> {
    loop {
        let after: i64 = store.with(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT COALESCE((SELECT last_position FROM sync_cursor WHERE business_id=?1 AND stream_id='feed'),0)",
                    [&link.business_id],
                    |row| row.get(0),
                )
            })?)
        })?;
        let page = feed(client, &link.device_id, &link.trusted, after)?;
        // The page and the cursor are saved together, so a crash repeats or
        // skips nothing.
        store.with(|db| {
            db.replicate(|tx| -> Result<()> {
                retry_held(tx, &link.business_id)?;
                for event in &page.events {
                    outcome.conflicts += apply_shared(tx, &link.business_id, event)?;
                    outcome.received += 1;
                }
                hold_orphans(tx, &link.business_id)?;
                save_cursor(tx, &link.business_id, page.position)?;
                Ok(())
            })
        })?;
        if !page.more {
            return Ok(());
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub sent: usize,
    pub received: usize,
    pub conflicts: usize,
}

/// One round: send what is queued, then receive what others changed.
pub fn sync_once(store: &impl Store, client: &Client) -> Result<Outcome> {
    let link = store.with(|db| link(db))?;
    match link.status.as_str() {
        "active" => {}
        "recovering" => {
            return Err(SyncError::Refused {
                code: "recovering".into(),
                message: "Finish restoring this computer first.".into(),
            });
        }
        _ => {
            return Err(SyncError::Refused {
                code: "device_revoked".into(),
                message: "This computer was disconnected from the business.".into(),
            });
        }
    }
    let mut outcome = Outcome::default();
    let done = push(store, client, &link, link.epoch, &mut outcome)
        .and_then(|()| pull(store, client, &link, &mut outcome));
    match &done {
        Ok(()) => store.with(|db| {
            db.transaction(|tx| -> Result<()> {
                tx.execute(
                    &format!("UPDATE sync_connection SET last_success_at={NOW},last_error=NULL WHERE id=1"),
                    [],
                )?;
                Ok(())
            })
        })?,
        Err(error) => store.with(|db| later(db, error))?,
    }
    done.map(|()| outcome)
}

/// Where this computer's service is, for the host to reach it.
pub fn service_address(db: &Database) -> Result<Option<String>> {
    Ok(db.read(|c| {
        c.query_row(
            "SELECT server_url FROM sync_connection WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()
    })?)
}

/// Whether the background worker should run a round now.
pub fn is_due(db: &Database) -> Result<bool> {
    Ok(db.read(|c| {
        c.query_row(
            "SELECT status='active' AND CASE
                WHEN EXISTS(SELECT 1 FROM outbox WHERE state='pending' AND next_attempt_at>strftime('%Y-%m-%dT%H:%M:%fZ','now')) THEN 0
                WHEN EXISTS(SELECT 1 FROM outbox WHERE state IN ('pending','sending')) THEN 1
                ELSE last_success_at IS NULL OR last_success_at<strftime('%Y-%m-%dT%H:%M:%fZ','now','-'||?1||' seconds') END
             FROM sync_connection WHERE id=1",
            [PULL_EVERY_SECONDS],
            |row| row.get(0),
        )
        .optional()
    })?
    .unwrap_or(false))
}

// What people see ----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    /// `local_only`, `synced`, `pending`, `failed`, `conflict`, `recovering` or `revoked`.
    pub state: &'static str,
    /// This computer joined a business that another one had connected.
    pub joined: bool,
    /// The branch this computer records for, once it is connected.
    pub branch_id: Option<String>,
    pub server_url: Option<String>,
    pub waiting: i64,
    pub set_aside: i64,
    pub conflicts: i64,
    /// UTC. Figures from other branches are no newer than this.
    pub last_success_at: Option<String>,
    pub last_error: Option<String>,
}

pub fn status(db: &Database, actor: &Actor) -> Result<SyncStatus> {
    Ok(context::read(db, actor, |session| {
        let connection = session.connection();
        let found: Option<(String, String, Option<String>, Option<String>)> = connection
            .query_row(
                "SELECT status,server_url,last_success_at,last_error FROM sync_connection WHERE id=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let count = |sql: &str| connection.query_row(sql, [], |row| row.get::<_, i64>(0));
        let waiting =
            count("SELECT count(*) FROM outbox WHERE state IN ('pending','sending','failed')")?;
        let set_aside = count("SELECT count(*) FROM outbox WHERE state='quarantined'")?;
        let conflicts = count(
            "SELECT count(*) FROM sync_exception WHERE state<>'resolved' AND kind<>'waiting_for_record'",
        )?;
        let Some((status, server_url, last_success_at, last_error)) = found else {
            return Ok(SyncStatus {
                state: "local_only",
                joined: false,
                branch_id: None,
                server_url: None,
                waiting: 0,
                set_aside: 0,
                conflicts: 0,
                last_success_at: None,
                last_error: None,
            });
        };
        let joined = count("SELECT count(*) FROM audit_log WHERE action='sync.joined'")? > 0;
        Ok(SyncStatus {
            joined,
            branch_id: Some(session.device_branch_id.clone()),
            state: match status.as_str() {
                "recovering" => "recovering",
                "revoked" => "revoked",
                _ if set_aside > 0 => "failed",
                _ if conflicts > 0 => "conflict",
                _ if last_error.is_some() => "failed",
                _ if waiting > 0 => "pending",
                _ => "synced",
            },
            server_url: session.in_charge.then_some(server_url),
            waiting,
            set_aside,
            conflicts,
            last_success_at,
            last_error,
        })
    })?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictView {
    pub id: String,
    /// `edited_elsewhere`, `name_taken`, `stock_negative`, `over_credit_limit` or `cannot_apply`.
    pub kind: String,
    pub created_at: String,
    /// What each side holds, for a person to compare.
    pub detail: Value,
    /// Whether one version must be chosen, or it only has to be dealt with.
    pub needs_choice: bool,
}

/// A clash waits on the computer that sent the second version, so whoever is in
/// charge of it must be able to settle it.
fn may_decide(session: &context::Session<'_>) -> business_manager_operations::Result<()> {
    if session.in_charge {
        return Ok(());
    }
    session.require("sync.resolve", Scope::Business)
}

pub fn conflicts(db: &Database, actor: &Actor) -> Result<Vec<ConflictView>> {
    Ok(context::read(db, actor, |session| {
        may_decide(session)?;
        let mut statement = session.connection().prepare(
            "SELECT event_id,kind,created_at,detail FROM sync_exception WHERE business_id=?1 AND state<>'resolved' AND kind<>'waiting_for_record' ORDER BY rowid",
        )?;
        let rows = statement.query_map([&session.business_id], |row| {
            let kind: String = row.get(1)?;
            let detail: String = row.get(3)?;
            Ok(ConflictView {
                id: row.get(0)?,
                needs_choice: matches!(kind.as_str(), "edited_elsewhere" | "name_taken"),
                kind,
                created_at: row.get(2)?,
                detail: serde_json::from_str(&detail).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })?)
}

/// Records a person's decision as a new event. `keep` is `mine` or `theirs` when
/// a version must be chosen, and `noted` when the matter was dealt with another way.
pub fn resolve(db: &mut Database, actor: &Actor, id: &str, keep: &str, note: &str) -> Result<()> {
    Ok(context::write(
        db,
        actor,
        "Resolve sync conflict",
        |session| {
            may_decide(session)?;
            let found: Option<(String, String)> = session
            .connection()
            .query_row(
                "SELECT kind,detail FROM sync_exception WHERE business_id=?1 AND event_id=?2 AND state<>'resolved'",
                params![session.business_id, id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
            let (kind, detail) = found.ok_or(OpsError::NotFound("conflict"))?;
            let chooses = matches!(kind.as_str(), "edited_elsewhere" | "name_taken");
            if chooses != matches!(keep, "mine" | "theirs") || !(chooses || keep == "noted") {
                return Err(OpsError::invalid("keep", "Choose which version to keep."));
            }
            if kind == "cannot_apply" {
                return Err(OpsError::conflict(
                    "Rename the record here that uses the same name or number. The other one is then stored by itself.",
                ));
            }
            if kind == "name_taken" && keep == "theirs" {
                return Err(OpsError::conflict(
                    "Both records are real, so neither can replace the other. Rename this computer's record, then keep it.",
                ));
            }
            let note = note.trim();
            if note.is_empty() || note.chars().count() > 240 {
                return Err(OpsError::invalid(
                    "note",
                    "Say in a few words what was decided.",
                ));
            }
            let detail: Value = serde_json::from_str(&detail).unwrap_or_default();
            outbox::command(
                session.connection(),
                "sync.resolved",
                &session.user_id,
                &json!({"exceptionId": detail["id"], "keep": keep, "note": note}),
            )?;
            session.connection().execute(
            &format!("UPDATE sync_exception SET state='resolved',resolved_by=?2,resolved_at={NOW} WHERE event_id=?1"),
            params![id, session.user_id],
        )?;
            session.audit_event(
                "sync.conflict_resolved",
                "sync_exception",
                Some(id),
                Some(json!({"kind": kind, "keep": keep, "note": note})),
            )
        },
    )?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub device_id: String,
    pub branch_id: String,
    pub number_prefix: String,
    /// `active`, `recovering` or `revoked`.
    pub status: String,
    pub enrolled_at: String,
    pub last_seen_at: Option<String>,
}

/// Computers of this business, as the service knows them.
pub fn devices(store: &impl Store, actor: &Actor, client: &Client) -> Result<Vec<DeviceView>> {
    let link = store.with(|db| {
        context::read(db, actor, |session| {
            session.require("device.view", Scope::Any)
        })?;
        link(db)
    })?;
    client.call("GET", "/v1/devices", &link.device_id, &(), &link.trusted)
}
