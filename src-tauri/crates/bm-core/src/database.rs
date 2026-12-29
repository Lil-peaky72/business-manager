//! The database port. The persistence layer implements this trait; the desktop
//! shell calls nothing else. No schema, SQL or migration code belongs here.

use std::path::PathBuf;

/// Where the application may keep local files. The directory already exists.
#[derive(Debug, Clone)]
pub struct DatabaseContext {
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseInfo {
    pub schema_version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseErrorCode {
    OpenFailed,
    Locked,
    KeyUnavailable,
    MigrationFailed,
    IntegrityFailed,
    UnsupportedSchema,
    Internal,
}

/// `detail` goes to the local log only and must never contain secrets or records.
#[derive(Debug, Clone)]
pub struct DatabaseError {
    pub code: DatabaseErrorCode,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub enum Initialization {
    Ready,
    /// This build contains no database implementation.
    NotInstalled,
}

pub trait LocalDatabase: Send + Sync {
    /// Open the database and run any pending migrations. Must be safe to call
    /// again after a success or a failure, and must not use the network.
    fn initialize(&self, context: &DatabaseContext) -> Result<Initialization, DatabaseError>;

    /// Confirm the opened database can be read and passes its health checks.
    fn verify(&self) -> Result<DatabaseInfo, DatabaseError>;
}

/// Used until a real implementation is supplied. It stores nothing.
pub struct NotInstalledDatabase;

impl LocalDatabase for NotInstalledDatabase {
    fn initialize(&self, _: &DatabaseContext) -> Result<Initialization, DatabaseError> {
        Ok(Initialization::NotInstalled)
    }

    fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
        Err(DatabaseError {
            code: DatabaseErrorCode::Internal,
            detail: "verify called without a database implementation".into(),
        })
    }
}
