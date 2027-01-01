//! Exchanges records with the central service without ever being needed for
//! daily work.
//!
//! - A change and its event are committed together by the database crate; this
//!   crate only delivers events and receives shared records.
//! - An event is sent unchanged until the service says it is durably stored.
//!   A failure keeps it queued; nothing is ever dropped.
//! - Every request is signed by this computer, and every answer by the service.
//! - The database is never held while the network is used.
//!
//! See docs/architecture/SYNC_ARCHITECTURE.md and SYNC_CONTRACT.md.

mod client;
mod connect;
mod engine;
mod overview;
mod recovery;
mod wire;

use std::sync::{Arc, Mutex, PoisonError};

use business_manager_db::Database;
use business_manager_operations::OpsError;

pub use client::{Client, HttpTransport, Reply, Request, Transport};
pub use connect::{
    BranchInput, Invitation, JoinRequest, accept, connect, device_key_id, invite_person, join,
    open_branch, revoke_device,
};
pub use engine::{
    ConflictView, DeviceView, Outcome, SyncStatus, conflicts, devices, is_due, resolve,
    service_address, status, sync_once,
};
pub use overview::{
    AllBranches, BranchRow, ProductStock, StockEverywhere, all_branches, stock_everywhere,
};
pub use recovery::{RecoveryReport, finish_recovery, recover};
pub use wire::WireEvent;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// The network or the service cannot be reached. Work continues; try later.
    #[error("the central service cannot be reached: {0}")]
    Offline(String),
    /// The service refused the request. `code` is stable.
    #[error("{message}")]
    Refused { code: String, message: String },
    /// An answer was not signed by the service this computer is connected to.
    #[error("the answer did not come from the service this computer trusts")]
    Untrusted,
    #[error("this computer is not connected to a central service")]
    NotConnected,
    #[error(transparent)]
    Records(#[from] OpsError),
}

impl From<rusqlite::Error> for SyncError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Records(error.into())
    }
}
impl From<business_manager_db::DatabaseError> for SyncError {
    fn from(error: business_manager_db::DatabaseError) -> Self {
        Self::Records(error.into())
    }
}

pub(crate) type Result<T> = std::result::Result<T, SyncError>;

/// Access to the one open database. Each call holds it only for local work.
pub trait Store: Send + Sync {
    fn with<T>(&self, work: impl FnOnce(&mut Database) -> Result<T>) -> Result<T>;
}

impl Store for Mutex<Database> {
    fn with<T>(&self, work: impl FnOnce(&mut Database) -> Result<T>) -> Result<T> {
        work(&mut self.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<S: Store> Store for Arc<S> {
    fn with<T>(&self, work: impl FnOnce(&mut Database) -> Result<T>) -> Result<T> {
        (**self).with(work)
    }
}

pub(crate) fn random_hex(bytes: usize) -> Result<String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|_| OpsError::Storage("no random numbers".to_owned()))?;
    Ok(hex::encode(buffer))
}
