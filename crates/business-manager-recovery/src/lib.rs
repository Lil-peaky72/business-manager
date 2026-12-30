//! Getting a business back after a lost, broken or replaced computer.
//!
//! - The owner holds one generated recovery code. Every backup can be opened
//!   with that code alone, on any computer. The vendor cannot open one.
//! - A backup counts only after the finished file was opened again and its
//!   records were checked.
//! - A restore or a key change prepares and checks a complete copy first, then
//!   swaps it in. An interruption at any moment leaves the old or the new copy
//!   usable, and the old files are set aside, never deleted.
//!
//! See docs/architecture/BACKUP_AND_RECOVERY.md.

mod backup;
mod code;
mod container;
mod export;
mod restore;
mod swap;

use business_manager_operations::OpsError;
use zeroize::Zeroizing;

pub use backup::{
    BackupFile, BackupSettings, BackupStatus, Planned, Written, back_up, is_due, plan_now,
    plan_scheduled, run_scheduled, set_backup_settings, status,
};
pub use code::{NewCode, confirm_code, new_code, reset_owner_password};
pub use container::{Details, Manifest, inspect, open_backup};
pub use export::{
    COMPLETE_COPY, ExportResult, WORKBOOK, export_everything, record_export, write_everything,
};
pub use restore::{RestoreReport, prepare_restore, prepare_rotation};
pub use swap::{Prepared, WORK, finish_pending, remove_leftovers};

pub const DATABASE_FILE: &str = "business.db";
pub const KEY_FILE: &str = "database.key";

/// Wraps and unwraps bytes with a secret held by the operating system.
pub trait KeyProtector: Send + Sync {
    fn protect(&self, plain: &[u8]) -> std::result::Result<Vec<u8>, String>;
    fn unprotect(&self, protected: &[u8]) -> std::result::Result<Zeroizing<Vec<u8>>, String>;
}

#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    /// The file is not a backup, is incomplete, or was changed.
    #[error("this file is not a complete Business Manager backup, or it was changed")]
    Damaged,
    #[error("the recovery code does not open this backup")]
    WrongCode,
    /// Made by a newer version of the program.
    #[error("this backup was made by a newer version of Business Manager")]
    Newer,
    /// The records inside do not agree with each other.
    #[error("the records in this copy do not agree: {0}")]
    Inconsistent(String),
    #[error("a file could not be read or written: {0}")]
    File(String),
    #[error(transparent)]
    Records(#[from] OpsError),
}

impl From<std::io::Error> for RecoveryError {
    fn from(error: std::io::Error) -> Self {
        Self::File(error.to_string())
    }
}
impl From<rusqlite::Error> for RecoveryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Records(error.into())
    }
}
impl From<business_manager_db::DatabaseError> for RecoveryError {
    fn from(error: business_manager_db::DatabaseError) -> Self {
        match error {
            business_manager_db::DatabaseError::NewerSchemaVersion { .. } => Self::Newer,
            other => Self::Records(other.into()),
        }
    }
}
impl From<business_manager_seal::SealError> for RecoveryError {
    fn from(error: business_manager_seal::SealError) -> Self {
        Self::File(error.to_string())
    }
}

pub(crate) type Result<T> = std::result::Result<T, RecoveryError>;

pub(crate) fn random_id() -> Result<String> {
    Ok(hex::encode(business_manager_seal::random::<16>()?))
}
