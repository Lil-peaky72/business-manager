//! Restoring a backup, and changing the database key.

use std::path::Path;

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::OpsError;
use business_manager_operations::context;
use business_manager_seal::random;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::json;
use zeroize::Zeroizing;

use crate::code::append_event;
use crate::container::{self, Details, Opener};
use crate::swap::{Prepared, write_durably};
use crate::{DATABASE_FILE, KEY_FILE, KeyProtector, RecoveryError, Result, random_id};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub details: Details,
    /// New documents start with this, so a number lost with the old computer is
    /// never given out twice. `None` when the central service will assign it.
    pub number_prefix: Option<String>,
    /// The computer may only be read until it caught up with the service.
    pub must_catch_up: bool,
}

/// `HQ` becomes `HQR2`, then `HQR3`.
fn next_prefix(current: &str, epoch: i64) -> String {
    let base = current
        .rfind('R')
        .filter(|at| {
            *at > 0
                && current.len() > at + 1
                && current[at + 1..].bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(current, |at| &current[..at]);
    let suffix = format!("R{epoch}");
    let room = 24 - suffix.len();
    format!("{}{suffix}", base.chars().take(room).collect::<String>())
}

/// Writes the pair for a checked database: a copy under a new random key, and
/// that key protected by this computer's operating system. Then opens the pair
/// the way the program will.
fn write_pair(source: &Database, prepared: &Prepared, protector: &dyn KeyProtector) -> Result<()> {
    let key = Zeroizing::new(random::<32>()?);
    let protected = protector
        .protect(key.as_ref())
        .map_err(RecoveryError::File)?;
    let folder = prepared.path();
    source.backup_to(folder.join(DATABASE_FILE), key.as_ref())?;
    write_durably(&folder.join(KEY_FILE), &protected)?;
    let read_back = protector
        .unprotect(&std::fs::read(folder.join(KEY_FILE))?)
        .map_err(RecoveryError::File)?;
    let db = Database::open(folder.join(DATABASE_FILE), &read_back)?;
    container::check_records(&db)?;
    db.checkpoint()?;
    Ok(())
}

/// Prepares a restore without touching the current files. The caller shows the
/// report, closes the database and calls [`Prepared::commit`].
///
/// The code is the authority: it is the owner's, and it is all that is left when
/// a computer is lost. The host asks for the owner's sign-in as well when this
/// computer still holds a working business.
pub fn prepare_restore(
    backup: &Path,
    code: &str,
    data_dir: &Path,
    protector: &dyn KeyProtector,
) -> Result<(Prepared, RestoreReport)> {
    std::fs::create_dir_all(data_dir)?;
    let prepared = Prepared::new(data_dir)?;
    let copy = prepared.path().join("opened.db");
    let result = (|| {
        let (manifest, key) = container::extract(backup, &Opener::Code(code), &copy)?;
        // Brings an older backup up to this version.
        let mut db = Database::open(&copy, &key)?;
        container::check_records(&db)?;
        let details = container::details(&db, manifest)?;
        let number_prefix = continue_as_new(&mut db, &details)?;
        write_pair(&db, &prepared, protector)?;
        Ok(RestoreReport {
            must_catch_up: details.was_connected,
            number_prefix,
            details,
        })
    })();
    container::remove_database(&copy);
    match result {
        Ok(report) => Ok((prepared, report)),
        Err(error) => {
            prepared.discard();
            Err(error)
        }
    }
}

/// Makes sure the restored copy never repeats a number or an event that the old
/// computer already used.
fn continue_as_new(db: &mut Database, details: &Details) -> Result<Option<String>> {
    let business = &details.manifest.business_id;
    if details.was_connected {
        // The service knows what was used. Until it answered, nothing is recorded.
        db.replicate(|tx| -> Result<()> {
            tx.execute(
                "UPDATE sync_connection SET status='recovering',last_error=NULL",
                [],
            )?;
            Ok(())
        })?;
        return Ok(None);
    }
    let event = random_id()?;
    db.transaction(|tx| -> Result<Option<String>> {
        let devices: Vec<(String, String, i64)> = tx
            .prepare("SELECT id,number_prefix,epoch FROM device WHERE business_id=?1 AND status='active' ORDER BY rowid")?
            .query_map([business], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut first = None;
        for (id, prefix, epoch) in devices {
            let mut epoch = epoch + 1;
            let mut fresh = next_prefix(&prefix, epoch);
            while tx
                .query_row(
                    "SELECT 1 FROM device WHERE business_id=?1 AND number_prefix=?2",
                    params![business, fresh],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                epoch += 1;
                fresh = next_prefix(&prefix, epoch);
            }
            tx.execute(
                "UPDATE device SET number_prefix=?3,epoch=?4,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE business_id=?1 AND id=?2",
                params![business, id, fresh, epoch],
            )?;
            first.get_or_insert(fresh);
        }
        let owner: String = tx.query_row(
            "SELECT owner_user_id FROM business WHERE id=?1",
            [business],
            |row| row.get(0),
        )?;
        append_event(
            tx,
            &event,
            business,
            &owner,
            "backup.restored",
            Some(json!({"backup": details.manifest.backup_id, "made": details.manifest.created_at, "numberPrefix": first})),
        )?;
        Ok(first)
    })
}

/// Prepares the same records under a new random key, for when the old key may
/// be known to someone. The caller closes the database and commits.
pub fn prepare_rotation(
    db: &mut Database,
    actor: &Actor,
    data_dir: &Path,
    protector: &dyn KeyProtector,
) -> Result<Prepared> {
    context::read(db, actor, |session| session.require_in_charge())?;
    container::check_file_and_records(db)?;
    let may_record: bool = db.read(|c| {
        c.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sync_connection WHERE status<>'active')",
            [],
            |row| row.get(0),
        )
    })?;
    if !may_record {
        return Err(OpsError::conflict(
            "Finish the recovery of this computer before changing its key.",
        )
        .into());
    }
    context::write(db, actor, "Change database key", |session| {
        session.audit_event(
            "recovery.key_change_started",
            "business",
            Some(&session.business_id),
            None,
        )
    })?;
    let prepared = Prepared::new(data_dir)?;
    match write_pair(db, &prepared, protector) {
        Ok(()) => Ok(prepared),
        Err(error) => {
            prepared.discard();
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::next_prefix;

    #[test]
    fn prefixes_stay_short_and_differ() {
        assert_eq!(next_prefix("HQ", 2), "HQR2");
        assert_eq!(next_prefix("HQR2", 3), "HQR3");
        assert_eq!(next_prefix("R2", 2), "R2R2");
        assert_eq!(next_prefix("STORE", 2), "STORER2");
        assert_eq!(
            next_prefix(&"A".repeat(24), 12),
            format!("{}R12", "A".repeat(21))
        );
    }
}
