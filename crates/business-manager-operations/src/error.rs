use std::fmt;

use business_manager_db::DatabaseError;
use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpsError {
    NotAuthenticated,
    /// The signed-in user lacks this permission, or a separation-of-duties rule applies.
    Denied {
        permission: String,
        message: String,
    },
    NotFound(&'static str),
    Invalid {
        field: &'static str,
        message: String,
    },
    Conflict(String),
    InsufficientStock(String),
    /// The licence ended. Only downloading, backup, restore and a new licence work.
    LicenceEnded,
    /// The licence asks this computer to reach the internet before work goes on.
    NeedsInternet,
    /// The local database is not open.
    Unavailable,
    /// Details stay in Rust; the screen only learns that the operation failed.
    Storage(String),
}

impl OpsError {
    pub fn invalid(field: &'static str, message: impl Into<String>) -> Self {
        Self::Invalid {
            field,
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub fn denied(permission: &str) -> Self {
        Self::Denied {
            permission: permission.to_owned(),
            message: "You do not have permission to do this.".to_owned(),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAuthenticated => "not_authenticated",
            Self::Denied { .. } => "permission_denied",
            Self::NotFound(_) => "not_found",
            Self::Invalid { .. } => "invalid",
            Self::Conflict(_) => "conflict",
            Self::InsufficientStock(_) => "insufficient_stock",
            Self::LicenceEnded => "licence_ended",
            Self::NeedsInternet => "needs_internet",
            Self::Unavailable => "unavailable",
            Self::Storage(_) => "storage",
        }
    }
}

impl fmt::Display for OpsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAuthenticated => f.write_str("Sign in again to continue."),
            Self::Denied { message, .. } => f.write_str(message),
            Self::NotFound(what) => write!(f, "That {what} was not found."),
            Self::Invalid { message, .. } | Self::Conflict(message) => f.write_str(message),
            Self::InsufficientStock(message) => f.write_str(message),
            Self::LicenceEnded => f.write_str(
                "The licence has ended. The owner can still download all records and enter a new licence.",
            ),
            Self::NeedsInternet => f.write_str(
                "This computer must connect to the internet. The program opens again as soon as it does.",
            ),
            Self::Unavailable => f.write_str("The local database is not available."),
            Self::Storage(_) => {
                f.write_str("The local data operation failed. Nothing was changed.")
            }
        }
    }
}

impl std::error::Error for OpsError {}

impl Serialize for OpsError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("OpsError", 3)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        let field = match self {
            Self::Invalid { field, .. } => Some(*field),
            _ => None,
        };
        state.serialize_field("field", &field)?;
        state.end()
    }
}

impl From<rusqlite::Error> for OpsError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(ref failure, _)
                if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Self::conflict("This conflicts with an existing record.")
            }
            other => Self::Storage(other.to_string()),
        }
    }
}

impl From<DatabaseError> for OpsError {
    fn from(error: DatabaseError) -> Self {
        Self::Storage(error.to_string())
    }
}
