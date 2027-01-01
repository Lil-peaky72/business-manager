//! Business rules for the catalogue, wholesale prices, stock locations, the
//! stock ledger, sales, customer payments and returns, and audit history.
//!
//! Every public operation takes the authenticated [`bm_core::actor::Actor`],
//! resolves the tenant, device and permissions inside its own database
//! transaction, and records its audit event in that same transaction.
//! Nothing here accepts a business or user identifier from a caller.

pub mod amounts;
pub mod audit;
pub mod catalog;
pub mod context;
pub mod costing;
pub mod customers;
mod error;
pub mod import;
pub mod insight;
pub mod integrity;
pub mod locations;
pub mod money;
pub mod notices;
pub mod payables;
pub mod payments;
pub mod pricing;
pub mod purchasing;
pub mod reports;
pub mod returns;
pub mod sales;
pub mod settings;
pub mod stock;
pub mod suppliers;
pub mod transfers;

pub use error::OpsError;

pub type Result<T> = std::result::Result<T, OpsError>;
