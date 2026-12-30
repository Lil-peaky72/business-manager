//! Looks for a newer approval at the vendor's address.
//!
//! It only reads one file, whose name the vendor's side works out in the same
//! way, and sends nothing about the business.

use business_manager_licensing::installed;
use business_manager_operations::OpsError;
use business_manager_sync::{HttpTransport, Request, Transport};

use crate::database::EncryptedDatabase;

/// Whether something new was stored.
pub fn fetch(database: &EncryptedDatabase) -> Result<bool, OpsError> {
    let trusted = database.licence_keys();
    let Some(address) = &trusted.address else {
        return Err(OpsError::conflict(
            "This version receives licences by text only. Paste the text your vendor sent.",
        ));
    };
    let Some(name) = database.with_operations(|db| installed::parcel_name(db))? else {
        return Ok(false);
    };
    // The database is not held while the internet answers, or does not.
    let answer = HttpTransport::new(address)
        .map_err(|_| OpsError::conflict("The vendor's address in this version is not usable."))?
        .send(&Request {
            method: "GET",
            path: format!("/{name}"),
            headers: Vec::new(),
            body: Vec::new(),
        })
        .map_err(|detail| {
            log::warn!("licence: {detail}");
            OpsError::conflict("The internet or your vendor's address cannot be reached. Try again later, or paste the licence text.")
        })?;
    match answer.status {
        200 => database.with_operations(|db| installed::receive(db, trusted, &answer.body)),
        404 => Err(OpsError::NotFound("licence")),
        status => {
            log::warn!("licence: the vendor's address answered {status}");
            Err(OpsError::conflict(
                "Your vendor's address had a problem. Try again later.",
            ))
        }
    }
}
