//! Bringing a restored computer up to date before it may record anything.
//!
//! A backup is older than the moment it is restored. Whatever this computer
//! sent after the backup is fetched back from the service, whatever the backup
//! still had queued is sent, and the computer continues under a new epoch and a
//! new document number prefix, so no number or event is ever used twice. What
//! was recorded after the backup and never sent is lost, and the owner is told.

use bm_core::actor::Actor;
use business_manager_db::outbox;
use business_manager_operations::OpsError;
use business_manager_operations::{audit, context, integrity, stock};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::Client;
use crate::connect::{Enrolled, parse_code, trusted_key};
use crate::engine::{self, Outcome};
use crate::wire::WireEvent;
use crate::{Result, Store, SyncError, random_hex};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryReport {
    /// Events sent after the backup that were brought back.
    pub recovered: usize,
    /// Events the backup still held that were sent now.
    pub resent: usize,
    /// UTC time of the newest event known. Anything later was lost.
    pub complete_until: Option<String>,
    pub number_prefix: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    events: Vec<WireEvent>,
    more: bool,
}

/// Replays what the service has and takes the new identity. The computer stays
/// read-only until [`finish_recovery`]. Safe to repeat after an interruption
/// with the same key.
pub fn recover(store: &impl Store, client: &Client, code: &str) -> Result<RecoveryReport> {
    let code = parse_code(code)?;
    let old = store.with(|db| engine::link(db))?;
    if old.status != "recovering" {
        return Err(OpsError::conflict("This computer is not being restored.").into());
    }
    let trusted = trusted_key(client, &code)?;
    let fresh: Enrolled = client.call(
        "POST",
        "/v1/replace",
        &old.device_id,
        &json!({"code": code.secret, "businessId": old.business_id, "deviceId": old.device_id, "publicKey": client.public_key()}),
        &trusted,
    )?;
    let old = engine::Link { trusted, ..old };
    if fresh.device_id != old.device_id || fresh.business_id != old.business_id {
        return Err(SyncError::Untrusted);
    }
    let old_epoch = old.epoch;

    // First what the backup still holds, unchanged and under its old numbers.
    let mut outcome = Outcome::default();
    engine::push(store, client, &old, old_epoch, &mut outcome)?;

    // Then what this computer sent after the backup was made.
    let mut recovered = 0;
    loop {
        let after: i64 = store.with(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT max(COALESCE((SELECT max(seq) FROM outbox WHERE stream_id=?1 AND epoch=?2),0),
                                COALESCE((SELECT max(seq) FROM inbox WHERE origin_stream=?1 AND epoch=?2),0))",
                    params![old.device_id, old_epoch],
                    |row| row.get(0),
                )
            })?)
        })?;
        let page: Page = client.call(
            "GET",
            &format!("/v1/recovery?epoch={old_epoch}&after={after}"),
            &old.device_id,
            &(),
            &old.trusted,
        )?;
        store.with(|db| {
            db.replicate(|tx| -> Result<()> {
                for (next, event) in (after + 1..).zip(&page.events) {
                    if !event.is_intact() || event.seq != next || event.stream_id != old.device_id {
                        return Err(SyncError::Untrusted);
                    }
                    let payload: Value = serde_json::from_str(&event.payload).map_err(|_| SyncError::Untrusted)?;
                    outbox::apply_payload(tx, &payload)?;
                    tx.execute(
                        "INSERT INTO inbox(event_id,business_id,origin_stream,epoch,seq,payload_hash,applied_at)
                         VALUES (?1,?2,?3,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
                        params![event.event_id, old.business_id, event.stream_id, event.epoch, event.seq,
                            hex::decode(&event.payload_hash).unwrap_or_default()],
                    )?;
                }
                stock::rebuild_balances(tx, &old.business_id)?;
                Ok(())
            })
        })?;
        recovered += page.events.len();
        if !page.more {
            break;
        }
    }
    engine::pull(store, client, &old, &mut outcome)?;

    let complete_until = store.with(|db| {
        let report = db.replicate(|tx| -> Result<Option<String>> {
            tx.execute(
                "UPDATE device SET number_prefix=?3,epoch=?4,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE business_id=?1 AND id=?2",
                params![old.business_id, old.device_id, fresh.number_prefix, fresh.epoch],
            )?;
            tx.execute(
                "UPDATE sync_connection SET server_key=?1,last_error=NULL WHERE id=1",
                [old.trusted.as_bytes().to_vec()],
            )?;
            Ok(tx.query_row(
                "SELECT max(occurred_at) FROM audit_log WHERE business_id=?1",
                [&old.business_id],
                |row| row.get(0),
            )?)
        })?;
        Ok(report)
    })?;
    Ok(RecoveryReport {
        recovered,
        resent: outcome.sent,
        complete_until,
        number_prefix: fresh.number_prefix,
    })
}

/// Whoever is in charge of this computer confirms that stock and cash were counted. Only then may this
/// computer record again, and only if its records agree with each other.
pub fn finish_recovery(
    store: &impl Store,
    actor: &Actor,
    client: &Client,
    note: &str,
) -> Result<()> {
    let note = note.trim().to_owned();
    if note.is_empty() || note.chars().count() > 240 {
        return Err(OpsError::invalid("note", "Say how stock and cash were checked.").into());
    }
    let (link, epoch) = store.with(|db| {
        let epoch: i64 = context::read(db, actor, |session| {
            session.require_in_charge()?;
            let failed: Vec<String> =
                integrity::record_checks(session.connection(), &session.business_id)?
                    .into_iter()
                    .filter(|check| !check.ok)
                    .map(|check| check.code)
                    .collect();
            if !failed.is_empty() {
                return Err(OpsError::conflict(format!(
                    "The restored records do not agree ({}). Do not continue with this copy.",
                    failed.join(", ")
                )));
            }
            Ok(session.connection().query_row(
                "SELECT epoch FROM device WHERE business_id=?1 AND id=?2",
                params![session.business_id, session.device_id],
                |row| row.get(0),
            )?)
        })?;
        Ok((engine::link(db)?, epoch))
    })?;
    if link.status != "recovering" {
        return Err(OpsError::conflict("This computer is not being restored.").into());
    }
    if epoch <= link.epoch {
        return Err(
            OpsError::conflict("Bring this computer up to date with the service first.").into(),
        );
    }
    let _: Value = client.call(
        "POST",
        "/v1/recovered",
        &link.device_id,
        &json!({"epoch": epoch}),
        &link.trusted,
    )?;
    store.with(|db| {
        db.replicate(|tx| -> Result<()> {
            tx.execute("UPDATE sync_connection SET status='active',epoch=?1 WHERE id=1", [epoch])?;
            Ok(())
        })?;
        db.transaction(|tx| -> Result<()> {
            let (branch, prefix, now): (String, String, String) = tx.query_row(
                "SELECT branch_id,number_prefix,strftime('%Y-%m-%dT%H:%M:%fZ','now') FROM device WHERE business_id=?1 AND id=?2",
                params![link.business_id, link.device_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            audit::append(
                tx,
                &audit::Entry {
                    id: &random_hex(16)?,
                    business_id: &link.business_id,
                    branch_id: Some(&branch),
                    device_id: &link.device_id,
                    actor_user_id: &actor.user_id,
                    action: "sync.recovery_finished",
                    entity_type: "device",
                    entity_id: Some(&link.device_id),
                    occurred_at: &now,
                    reason: Some(&note),
                    before_json: None,
                    after_json: Some(json!({"prefix": prefix, "epoch": epoch}).to_string()),
                },
            )?;
            Ok(())
        })
    })
}
