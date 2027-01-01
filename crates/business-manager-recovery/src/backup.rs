//! Making backups, checking them, and removing old ones when the owner said so.

use std::fs;
use std::path::{Path, PathBuf};

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::OpsError;
use business_manager_operations::context::{self, Session};
use business_manager_seal::random;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeroize::Zeroizing;

use crate::code::{ActiveKey, active_key};
use crate::container::{self, NewBackup, Opener};
use crate::{RecoveryError, Result, random_id};

const EXTENSION: &str = "bmbackup";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    /// A folder that exists, preferably on another drive.
    pub folder: String,
    /// `None` turns scheduled backups off.
    pub every_days: Option<u32>,
    /// `None` keeps every backup.
    pub keep_last: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub id: String,
    pub folder: String,
    pub file_name: String,
    pub size_bytes: i64,
    pub automatic: bool,
    pub created_at: String,
    /// The file is still where it was written.
    pub found: bool,
    /// It opens with the recovery code in use now, not with an earlier one.
    pub current_code: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    /// Without a confirmed recovery code no backup can be made.
    pub code_confirmed_at: Option<String>,
    pub settings: Option<BackupSettings>,
    /// The backup folder is on the same drive as the records, so losing the
    /// drive loses both.
    pub same_drive: Option<bool>,
    pub overdue: bool,
    /// Newest first, at most 50.
    pub backups: Vec<BackupFile>,
}

fn load_settings(session: &Session<'_>) -> rusqlite::Result<Option<BackupSettings>> {
    session
        .connection()
        .query_row(
            "SELECT folder,every_days,keep_last FROM backup_setting WHERE business_id=?1",
            [&session.business_id],
            |row| {
                Ok(BackupSettings {
                    folder: row.get(0)?,
                    every_days: row.get(1)?,
                    keep_last: row.get(2)?,
                })
            },
        )
        .optional()
}

#[cfg(windows)]
fn drive(path: &Path) -> Option<String> {
    let path = fs::canonicalize(path).ok()?;
    let first = path.components().next()?;
    Some(first.as_os_str().to_string_lossy().to_lowercase())
}
#[cfg(unix)]
fn drive(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.dev())
}

/// Checks a folder a person chose for files the program will write.
pub(crate) fn usable_folder(folder: &str, data_dir: &Path) -> Result<PathBuf> {
    let invalid = |message: &str| RecoveryError::from(OpsError::invalid("folder", message));
    let path = PathBuf::from(folder.trim());
    if folder.trim().len() > 1000 || !path.is_absolute() || !path.is_dir() {
        return Err(invalid("Choose a folder that exists."));
    }
    let inside = fs::canonicalize(&path)?.starts_with(fs::canonicalize(data_dir)?);
    if inside {
        return Err(invalid(
            "Choose a folder outside the program's own data folder.",
        ));
    }
    Ok(path)
}

pub fn set_backup_settings(
    db: &mut Database,
    actor: &Actor,
    data_dir: &Path,
    input: &BackupSettings,
) -> Result<()> {
    let folder = usable_folder(&input.folder, data_dir)?;
    if input.every_days.is_some_and(|d| !(1..=365).contains(&d)) {
        return Err(OpsError::invalid("everyDays", "Choose from 1 to 365 days.").into());
    }
    if input.keep_last.is_some_and(|n| !(2..=1000).contains(&n)) {
        return Err(OpsError::invalid("keepLast", "Keep at least 2 backups.").into());
    }
    context::write(db, actor, "Change backup settings", |session| {
        session.require_in_charge()?;
        session.connection().execute(
            "INSERT INTO backup_setting(business_id,folder,every_days,keep_last,updated_by,updated_at) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(business_id) DO UPDATE SET folder=excluded.folder,every_days=excluded.every_days,
               keep_last=excluded.keep_last,updated_by=excluded.updated_by,updated_at=excluded.updated_at",
            params![session.business_id, folder.to_string_lossy(), input.every_days, input.keep_last, session.user_id, session.now],
        )?;
        session.audit_event(
            "backup.settings_changed",
            "business",
            Some(&session.business_id),
            Some(json!({"everyDays": input.every_days, "keepLast": input.keep_last})),
        )
    })?;
    Ok(())
}

/// A backup is due `every_days` after the last one, or at once if there is none.
const DUE: &str = "SELECT EXISTS(SELECT 1 FROM backup_setting s
   WHERE s.every_days IS NOT NULL
     AND EXISTS(SELECT 1 FROM recovery_key k WHERE k.business_id=s.business_id AND k.confirmed_at IS NOT NULL)
     AND COALESCE((SELECT max(created_at) FROM backup_record r WHERE r.business_id=s.business_id),'')
         <=strftime('%Y-%m-%dT%H:%M:%fZ','now','-'||s.every_days||' days'))";

pub fn is_due(db: &Database) -> Result<bool> {
    Ok(db.read(|c| c.query_row(DUE, [], |row| row.get(0)))?)
}

pub fn status(db: &Database, actor: &Actor, data_dir: &Path) -> Result<BackupStatus> {
    Ok(context::read(db, actor, |session| {
        session.require_in_charge()?;
        let connection = session.connection();
        let settings = load_settings(session)?;
        let key: Option<(String, String)> = connection
            .query_row(
                "SELECT id,confirmed_at FROM recovery_key WHERE business_id=?1 AND confirmed_at IS NOT NULL
                 ORDER BY confirmed_at DESC,rowid DESC LIMIT 1",
                [&session.business_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let mut statement = connection.prepare(
            "SELECT id,folder,file_name,size_bytes,automatic,created_at,recovery_key_id FROM backup_record
             WHERE business_id=?1 AND removed_at IS NULL ORDER BY rowid DESC LIMIT 50",
        )?;
        let backups = statement
            .query_map([&session.business_id], |row| {
                let (folder, file_name): (String, String) = (row.get(1)?, row.get(2)?);
                let used: String = row.get(6)?;
                Ok(BackupFile {
                    id: row.get(0)?,
                    found: Path::new(&folder).join(&file_name).is_file(),
                    folder,
                    file_name,
                    size_bytes: row.get(3)?,
                    automatic: row.get(4)?,
                    created_at: row.get(5)?,
                    current_code: key.as_ref().is_some_and(|(id, _)| *id == used),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(BackupStatus {
            same_drive: settings
                .as_ref()
                .and_then(|s| Some(drive(Path::new(&s.folder))? == drive(data_dir)?)),
            overdue: connection.query_row(DUE, [], |row| row.get(0))?,
            code_confirmed_at: key.map(|(_, at)| at),
            settings,
            backups,
        })
    })?)
}

struct Plan {
    id: String,
    business_id: String,
    user_id: String,
    folder: PathBuf,
    file_name: String,
    keep_last: Option<u32>,
    now: String,
    automatic: bool,
    key: ActiveKey,
    /// This copy may add events; false while recovering or cut off.
    may_record: bool,
}

fn no_code() -> OpsError {
    OpsError::conflict(
        "Set up the recovery code first. Without it nobody could open the backup on another computer.",
    )
}

/// The owner makes a backup now. Holds the database until it is finished; a
/// host with other work to do uses [`plan_now`], [`Planned::write`] and
/// [`Written::record`] instead.
pub fn back_up(
    db: &mut Database,
    actor: &Actor,
    data_dir: &Path,
    app_version: &str,
) -> Result<BackupFile> {
    plan_now(db, actor)?
        .write(db, data_dir, app_version)?
        .record(db)
}

/// Makes the scheduled backup, if one is due, on behalf of the owner who set it.
pub fn run_scheduled(
    db: &mut Database,
    data_dir: &Path,
    app_version: &str,
) -> Result<Option<BackupFile>> {
    plan_scheduled(db)?
        .map(|planned| planned.write(db, data_dir, app_version)?.record(db))
        .transpose()
}

/// Decides on a backup the owner asked for.
pub fn plan_now(db: &Database, actor: &Actor) -> Result<Planned> {
    context::read(db, actor, |session| session.require_in_charge())?;
    plan(db, &actor.user_id, &actor.business_id, false).map(Planned)
}

/// Decides on the scheduled backup, if one is due.
pub fn plan_scheduled(db: &Database) -> Result<Option<Planned>> {
    if !is_due(db)? {
        return Ok(None);
    }
    let (business, user): (String, String) = db.read(|c| {
        c.query_row(
            "SELECT business_id,updated_by FROM backup_setting",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })?;
    plan(db, &user, &business, true).map(|plan| Some(Planned(plan)))
}

fn plan(db: &Database, user_id: &str, business_id: &str, automatic: bool) -> Result<Plan> {
    let key = db
        .read(|c| Ok(active_key(c, business_id)))??
        .ok_or_else(no_code)?;
    let id = random_id()?;
    let (folder, keep_last, now, stamp, may_record): (
        Option<String>,
        Option<u32>,
        String,
        String,
        bool,
    ) = db.read(|c| {
        c.query_row(
            "SELECT (SELECT folder FROM backup_setting WHERE business_id=?1),
                    (SELECT keep_last FROM backup_setting WHERE business_id=?1),
                    strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%d %H-%M-%S','now'),
                    NOT EXISTS(SELECT 1 FROM sync_connection WHERE status<>'active')",
            [business_id],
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
    })?;
    let folder = folder.ok_or_else(|| OpsError::conflict("Choose a backup folder first."))?;
    let folder = PathBuf::from(folder);
    if !folder.is_dir() {
        return Err(OpsError::conflict(
            "The backup folder cannot be reached. Connect the drive or choose another folder.",
        )
        .into());
    }
    Ok(Plan {
        file_name: format!("Business Manager {stamp} {}.{EXTENSION}", &id[..6]),
        id,
        business_id: business_id.to_owned(),
        user_id: user_id.to_owned(),
        folder,
        keep_last,
        now,
        automatic,
        key,
        may_record,
    })
}

/// A backup that was decided on, with its name and key.
pub struct Planned(Plan);

/// A finished and checked file that is not in the list yet.
pub struct Written {
    plan: Plan,
    size: i64,
}

impl Planned {
    /// The long part: copies the records, writes the file, reads it back and
    /// checks it. `source` may be a second connection, so work goes on meanwhile.
    pub fn write(self, source: &Database, data_dir: &Path, app_version: &str) -> Result<Written> {
        let plan = self.0;
        let work = data_dir.join(crate::WORK);
        fs::create_dir_all(&work)?;
        let copy = work.join(format!("backup-{}.db", plan.id));
        let target = plan.folder.join(&plan.file_name);
        let partial = plan.folder.join(format!("{}.partial", plan.file_name));

        let made = (|| {
            let key = Zeroizing::new(random::<32>()?);
            source.backup_to(&copy, key.as_ref())?;
            let size = container::write(
                &partial,
                &copy,
                key.as_ref(),
                &plan.key,
                &NewBackup {
                    backup_id: &plan.id,
                    business_id: &plan.business_id,
                    created_at: &plan.now,
                    app_version,
                    schema_version: source.schema_version()?,
                },
            )?;
            // Read back from the destination, as a restore would.
            container::verify(&partial, &Opener::Key(&plan.key.secret), &work)?;
            fs::rename(&partial, &target)?;
            Ok(size)
        })();
        container::remove_database(&copy);
        match made {
            Ok(size) => Ok(Written {
                size: i64::try_from(size).unwrap_or(i64::MAX),
                plan,
            }),
            Err(error) => {
                let _ = fs::remove_file(&partial);
                Err(error)
            }
        }
    }
}

impl Written {
    /// Lists the file and removes old ones, when the owner chose that.
    pub fn record(self, db: &mut Database) -> Result<BackupFile> {
        let Self { plan, size } = self;
        record(db, &plan, size)?;
        remove_old(db, &plan)?;
        Ok(BackupFile {
            id: plan.id,
            folder: plan.folder.to_string_lossy().into_owned(),
            file_name: plan.file_name,
            size_bytes: size,
            automatic: plan.automatic,
            created_at: plan.now,
            found: true,
            current_code: true,
        })
    }
}

fn record(db: &mut Database, plan: &Plan, size: i64) -> Result<()> {
    let insert = |tx: &rusqlite::Transaction<'_>| -> Result<()> {
        tx.execute(
            "INSERT INTO backup_record(id,business_id,recovery_key_id,folder,file_name,size_bytes,automatic,created_by,created_at,verified_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            params![plan.id, plan.business_id, plan.key.id, plan.folder.to_string_lossy(), plan.file_name, size,
                plan.automatic, plan.user_id, plan.now],
        )?;
        Ok(())
    };
    if !plan.may_record {
        return db.replicate(insert);
    }
    db.transaction(|tx| {
        insert(tx)?;
        crate::code::append_event(
            tx,
            &random_id()?,
            &plan.business_id,
            &plan.user_id,
            "backup.created",
            Some(json!({"file": plan.file_name, "bytes": size, "scheduled": plan.automatic})),
        )
    })
}

/// Removes the oldest files this program made, beyond the number the owner
/// chose to keep. The backup just made was verified, and at least one other
/// file is always kept, so this can never remove the last good copy.
fn remove_old(db: &mut Database, plan: &Plan) -> Result<()> {
    let Some(keep) = plan.keep_last else {
        return Ok(());
    };
    let files: Vec<(String, String, String)> = db.read(|c| {
        c.prepare(
            "SELECT id,folder,file_name FROM backup_record WHERE business_id=?1 AND removed_at IS NULL ORDER BY rowid DESC",
        )?
        .query_map([&plan.business_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect()
    })?;
    // Only files that can be seen count: an unplugged drive proves nothing.
    let old: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|(id, folder, name)| (id, Path::new(&folder).join(name)))
        .filter(|(_, path)| path.is_file())
        .skip(keep.max(2) as usize)
        .collect();
    for (id, path) in old {
        // Never a file that merely has the same name.
        if container::inspect(&path).is_ok_and(|m| m.backup_id == id)
            && fs::remove_file(&path).is_ok()
        {
            let note = |tx: &rusqlite::Transaction<'_>| -> Result<()> {
                tx.execute(
                    "UPDATE backup_record SET removed_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE business_id=?1 AND id=?2",
                    params![plan.business_id, id],
                )?;
                Ok(())
            };
            if plan.may_record {
                db.transaction(note)?;
            } else {
                db.replicate(note)?;
            }
        }
    }
    Ok(())
}
