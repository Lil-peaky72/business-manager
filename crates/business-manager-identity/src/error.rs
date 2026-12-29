use business_manager_db::DatabaseError;
use serde::Serialize;

/// Safe to send to the webview: no SQL, paths, hashes or input values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum IdentityError {
    #[error("invalid value for {0}")]
    Invalid(&'static str),
    #[error("this installation already has a business")]
    AlreadyRegistered,
    #[error("no business is registered")]
    NotRegistered,
    /// Same answer for an unknown login, wrong password or inactive account.
    #[error("sign-in failed")]
    InvalidCredentials,
    #[error("too many attempts; retry in {retry_after_seconds} seconds")]
    LockedOut { retry_after_seconds: i64 },
    #[error("not signed in")]
    NotAuthenticated,
    #[error("only the business owner may do this")]
    Forbidden,
    #[error("the local database is not ready")]
    Unavailable,
    #[error("internal error")]
    Internal,
}

impl From<rusqlite::Error> for IdentityError {
    fn from(_: rusqlite::Error) -> Self {
        IdentityError::Internal
    }
}

impl From<DatabaseError> for IdentityError {
    fn from(_: DatabaseError) -> Self {
        IdentityError::Internal
    }
}
