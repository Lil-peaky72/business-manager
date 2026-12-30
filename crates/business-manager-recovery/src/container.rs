//! One backup is one file.
//!
//! ```text
//! "BMBACKUP1\n"  header length (4 bytes, big endian)  header (JSON)  database
//! ```
//! The database part is a complete SQLCipher database with its own random key.
//! That key is sealed with the recovery key and bound to the manifest, and the
//! manifest holds the SHA-256 of the database part. The recovery key itself is
//! in the header, sealed with the recovery code. So the file and the code are
//! enough to restore, and changing any byte is detected.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use business_manager_db::Database;
use business_manager_operations::integrity;
use business_manager_seal::{
    PassphraseSealed, SealError, Sealed, open, open_with_passphrase, seal,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::code::{ActiveKey, context_of, normalise};
use crate::{RecoveryError, Result};

const MARK: &[u8] = b"BMBACKUP1\n";
const MAX_HEADER: u32 = 64 * 1024;

/// Readable without the code, so it names nothing about the business but an id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub backup_id: String,
    pub business_id: String,
    pub created_at: String,
    pub app_version: String,
    pub schema_version: i64,
    pub size_bytes: u64,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
struct Header {
    /// The manifest exactly as it was sealed.
    manifest: String,
    recovery: PassphraseSealed,
    key: Sealed,
}

/// What a backup holds, shown before the owner decides to restore it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub manifest: Manifest,
    pub business_name: String,
    /// UTC time of the newest event in it. Later work is not in this backup.
    pub complete_until: Option<String>,
    pub sales: i64,
    pub products: i64,
    pub customers: i64,
    /// Restoring this copy needs a new code from the central service.
    pub was_connected: bool,
}

pub(crate) struct NewBackup<'a> {
    pub backup_id: &'a str,
    pub business_id: &'a str,
    pub created_at: &'a str,
    pub app_version: &'a str,
    pub schema_version: i64,
}

fn hash_file(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let size = std::io::copy(&mut file, &mut hasher)?;
    Ok((size, hex::encode(hasher.finalize())))
}

/// Writes a new file from a finished database copy. Never replaces a file.
pub(crate) fn write(
    target: &Path,
    database: &Path,
    database_key: &[u8],
    recovery: &ActiveKey,
    about: &NewBackup<'_>,
) -> Result<u64> {
    let (size_bytes, sha256) = hash_file(database)?;
    let manifest = serde_json::to_string(&Manifest {
        backup_id: about.backup_id.to_owned(),
        business_id: about.business_id.to_owned(),
        created_at: about.created_at.to_owned(),
        app_version: about.app_version.to_owned(),
        schema_version: about.schema_version,
        size_bytes,
        sha256,
    })
    .expect("plain data serialises");
    let header = serde_json::to_vec(&Header {
        key: seal(&recovery.secret, database_key, manifest.as_bytes())?,
        recovery: recovery.sealed.clone(),
        manifest,
    })
    .expect("plain data serialises");
    let length = u32::try_from(header.len())
        .ok()
        .filter(|l| *l <= MAX_HEADER)
        .ok_or(RecoveryError::Damaged)?;

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    file.write_all(MARK)?;
    file.write_all(&length.to_be_bytes())?;
    file.write_all(&header)?;
    std::io::copy(&mut File::open(database)?, &mut file)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

fn read_header(path: &Path) -> Result<(File, Header, Manifest)> {
    let mut file = File::open(path)?;
    let mut mark = [0u8; MARK.len()];
    let mut length = [0u8; 4];
    let damaged = |_| RecoveryError::Damaged;
    file.read_exact(&mut mark).map_err(damaged)?;
    if mark != MARK {
        return Err(RecoveryError::Damaged);
    }
    file.read_exact(&mut length).map_err(damaged)?;
    let length = u32::from_be_bytes(length);
    if length > MAX_HEADER {
        return Err(RecoveryError::Damaged);
    }
    let mut header = vec![0u8; length as usize];
    file.read_exact(&mut header).map_err(damaged)?;
    let header: Header = serde_json::from_slice(&header).map_err(|_| RecoveryError::Damaged)?;
    let manifest: Manifest =
        serde_json::from_str(&header.manifest).map_err(|_| RecoveryError::Damaged)?;
    Ok((file, header, manifest))
}

/// Reads the manifest without the code. It is not proven genuine until opened.
pub fn inspect(path: &Path) -> Result<Manifest> {
    read_header(path).map(|(_, _, manifest)| manifest)
}

/// How the person opening a backup proves they may.
pub(crate) enum Opener<'a> {
    Code(&'a str),
    Key(&'a [u8]),
}

/// Copies the database out of a backup after checking every byte of it.
pub(crate) fn extract(
    path: &Path,
    opener: &Opener<'_>,
    target: &Path,
) -> Result<(Manifest, Zeroizing<Vec<u8>>)> {
    let (mut file, header, manifest) = read_header(path)?;
    let recovery = match opener {
        Opener::Key(key) => Zeroizing::new(key.to_vec()),
        Opener::Code(code) => open_with_passphrase(
            &normalise(code),
            &header.recovery,
            &context_of(&manifest.business_id),
        )
        .map_err(|_| RecoveryError::WrongCode)?,
    };
    let key = open(&recovery, &header.key, header.manifest.as_bytes()).map_err(|e| match e {
        SealError::CannotOpen => RecoveryError::Damaged,
        SealError::NoRandom => e.into(),
    })?;

    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        out.write_all(&buffer[..read])?;
        size += read as u64;
    }
    out.sync_all()?;
    drop(out);
    if size != manifest.size_bytes || hex::encode(hasher.finalize()) != manifest.sha256 {
        let _ = fs::remove_file(target);
        return Err(RecoveryError::Damaged);
    }
    Ok((manifest, key))
}

/// Confirms that the file is sound and its records agree with each other.
pub(crate) fn check_file_and_records(db: &Database) -> Result<()> {
    let report = db.integrity_check()?;
    if !report.is_clean() {
        return Err(RecoveryError::Inconsistent("database_file".to_owned()));
    }
    check_records(db)
}

/// Confirms that the records agree with each other. Opening a database already
/// checks the file itself, and a large one takes long to check twice.
pub(crate) fn check_records(db: &Database) -> Result<()> {
    let failed: Vec<String> = db.read(|c| {
        let business: Option<String> = c
            .query_row("SELECT id FROM business LIMIT 1", [], |row| row.get(0))
            .optional()?;
        let Some(business) = business else {
            return Ok(vec!["business".to_owned()]);
        };
        Ok(integrity::record_checks(c, &business)?
            .into_iter()
            .filter(|check| !check.ok)
            .map(|check| check.code)
            .collect())
    })?;
    if failed.is_empty() {
        Ok(())
    } else {
        Err(RecoveryError::Inconsistent(failed.join(", ")))
    }
}

pub(crate) fn details(db: &Database, manifest: Manifest) -> Result<Details> {
    let business = manifest.business_id.clone();
    Ok(db.read(|c| {
        c.query_row(
            "SELECT name,(SELECT max(occurred_at) FROM audit_log WHERE business_id=b.id),
                    (SELECT count(*) FROM sale WHERE business_id=b.id AND status='posted'),
                    (SELECT count(*) FROM product WHERE business_id=b.id),
                    (SELECT count(*) FROM customer WHERE business_id=b.id),
                    EXISTS(SELECT 1 FROM sync_connection)
             FROM business b WHERE id=?1",
            [&business],
            |row| {
                Ok(Details {
                    business_name: row.get(0)?,
                    complete_until: row.get(1)?,
                    sales: row.get(2)?,
                    products: row.get(3)?,
                    customers: row.get(4)?,
                    was_connected: row.get(5)?,
                    manifest,
                })
            },
        )
    })?)
}

/// Removes a database file with the files SQLite keeps beside it.
pub(crate) fn remove_database(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let _ = fs::remove_file(name);
    }
}

/// Opens a backup completely, checks its records and says what it holds.
/// Nothing is changed. `work_folder` takes an encrypted copy meanwhile.
pub fn open_backup(path: &Path, code: &str, work_folder: &Path) -> Result<Details> {
    verify(path, &Opener::Code(code), work_folder)
}

pub(crate) fn verify(path: &Path, opener: &Opener<'_>, work_folder: &Path) -> Result<Details> {
    fs::create_dir_all(work_folder)?;
    let copy = work_folder.join(format!("check-{}.db", crate::random_id()?));
    let result = (|| {
        let (manifest, key) = extract(path, opener, &copy)?;
        let db = Database::open(&copy, &key)?;
        check_records(&db)?;
        details(&db, manifest)
    })();
    remove_database(&copy);
    result
}
