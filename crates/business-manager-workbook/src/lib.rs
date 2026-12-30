//! Excel files, for people and not for programs: names instead of ids, dates as
//! dates, and money as it is written on paper.
//!
//! Every text is written as text, so nothing a customer typed can become a
//! formula. The files are not encrypted; whoever offers them must say so.

mod read;
mod records;
mod write;

use business_manager_operations::OpsError;

pub use read::read_rows;
pub use records::{Written, write_records};
pub use write::{write_report, write_template};

pub type Result<T> = std::result::Result<T, OpsError>;

fn failed(what: &str, error: impl std::fmt::Display) -> OpsError {
    OpsError::Storage(format!("{what}: {error}"))
}
