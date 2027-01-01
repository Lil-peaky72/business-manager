//! The owner's recovery code.
//!
//! It is generated, not chosen, so it cannot be guessed. It is shown once and
//! must be typed back before anything depends on it.

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_identity::password;
use business_manager_operations::context::{self, Session};
use business_manager_operations::{OpsError, audit};
use business_manager_seal::{PassphraseSealed, open_with_passphrase, random, seal_with_passphrase};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use zeroize::Zeroizing;

use crate::{RecoveryError, Result, random_id};

/// Letters and digits that are not mistaken for one another on paper.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 32 characters of 5 bits: 160 bits.
const LENGTH: usize = 32;

pub(crate) fn context_of(business_id: &str) -> Vec<u8> {
    format!("business-manager recovery key {business_id}").into_bytes()
}

fn generate() -> Result<Zeroizing<String>> {
    let bytes = Zeroizing::new(random::<LENGTH>()?);
    let mut code = Zeroizing::new(String::with_capacity(LENGTH + LENGTH / 4));
    for (at, byte) in bytes.iter().enumerate() {
        if at > 0 && at % 4 == 0 {
            code.push('-');
        }
        code.push(char::from(ALPHABET[usize::from(byte & 31)]));
    }
    Ok(code)
}

/// Accepts any case and spacing, and the letters people confuse with digits.
pub(crate) fn normalise(code: &str) -> Zeroizing<String> {
    Zeroizing::new(
        code.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCode {
    pub id: String,
    /// Shown once, to be written down. It is not stored anywhere.
    pub code: String,
}

pub(crate) fn require_owner(session: &Session<'_>) -> business_manager_operations::Result<()> {
    if session.is_owner {
        Ok(())
    } else {
        Err(OpsError::Denied {
            permission: "owner".to_owned(),
            message: "Only the owner can do this.".to_owned(),
        })
    }
}

/// Makes a code that takes effect once it is confirmed. Until then the previous
/// code, if any, stays in use. Backups made earlier keep their earlier code.
pub fn new_code(db: &mut Database, actor: &Actor) -> Result<NewCode> {
    context::read(db, actor, |session| {
        session.require_in_charge()?;
        Ok(())
    })?;
    // Sealing is slow on purpose, so it happens before the transaction.
    let code = generate()?;
    let secret = Zeroizing::new(random::<32>()?);
    let id = random_id()?;
    let sealed = seal_with_passphrase(
        &normalise(&code),
        secret.as_ref(),
        &context_of(&actor.business_id),
    )?;
    let sealed = serde_json::to_string(&sealed).expect("plain data serialises");
    context::write(db, actor, "Create recovery code", |session| {
        session.require_in_charge()?;
        session.connection().execute(
            "DELETE FROM recovery_key WHERE business_id=?1 AND confirmed_at IS NULL",
            [&session.business_id],
        )?;
        session.connection().execute(
            "INSERT INTO recovery_key(id,business_id,secret_key,sealed,created_by,created_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![id, session.business_id, secret.as_slice(), sealed, session.user_id, session.now],
        )?;
        session.audit_event("recovery.code_created", "recovery_key", Some(&id), None)
    })?;
    Ok(NewCode {
        id,
        code: code.to_string(),
    })
}

fn wrong_code() -> OpsError {
    OpsError::invalid("code", "That is not the recovery code. Check each group.")
}

/// Proves that the owner has the code by typing it back.
pub fn confirm_code(db: &mut Database, actor: &Actor, id: &str, code: &str) -> Result<()> {
    let sealed: String = context::read(db, actor, |session| {
        session.require_in_charge()?;
        session
            .connection()
            .query_row(
                "SELECT sealed FROM recovery_key WHERE business_id=?1 AND id=?2 AND confirmed_at IS NULL",
                params![session.business_id, id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(OpsError::NotFound("recovery code"))
    })?;
    let sealed: PassphraseSealed =
        serde_json::from_str(&sealed).map_err(|e| OpsError::Storage(e.to_string()))?;
    open_with_passphrase(&normalise(code), &sealed, &context_of(&actor.business_id))
        .map_err(|_| wrong_code())?;
    context::write(db, actor, "Confirm recovery code", |session| {
        session.require_in_charge()?;
        session.connection().execute(
            "UPDATE recovery_key SET confirmed_at=?3 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.now],
        )?;
        session.audit_event("recovery.code_confirmed", "recovery_key", Some(id), None)
    })?;
    Ok(())
}

pub(crate) struct ActiveKey {
    pub id: String,
    pub secret: Zeroizing<Vec<u8>>,
    pub sealed: PassphraseSealed,
}

pub(crate) fn active_key(connection: &Connection, business_id: &str) -> Result<Option<ActiveKey>> {
    let found: Option<(String, Vec<u8>, String)> = connection
        .query_row(
            "SELECT id,secret_key,sealed FROM recovery_key WHERE business_id=?1 AND confirmed_at IS NOT NULL
             ORDER BY confirmed_at DESC,rowid DESC LIMIT 1",
            [business_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((id, secret, sealed)) = found else {
        return Ok(None);
    };
    Ok(Some(ActiveKey {
        id,
        secret: Zeroizing::new(secret),
        sealed: serde_json::from_str(&sealed).map_err(|e| OpsError::Storage(e.to_string()))?,
    }))
}

/// Lets whoever is in charge of this computer back in with its recovery code after
/// forgetting the password: the owner, or on a branch's computer its manager. There
/// is no other way in: neither the vendor nor a support person has one.
pub fn reset_owner_password(db: &mut Database, code: &str, new_password: &str) -> Result<()> {
    let weak = |_| {
        OpsError::invalid(
            "newPassword",
            "Choose a password of at least 12 characters.",
        )
    };
    password::check_policy(new_password).map_err(weak)?;
    let owner: Option<(String, String)> = db.read(|c| {
        c.query_row("SELECT id,owner_user_id FROM business LIMIT 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
    })?;
    let (business, owner) = owner.ok_or(OpsError::NotFound("business"))?;
    // The code of a branch's computer never opens the owner's account.
    let owner = db.read(context::person_in_charge)?.unwrap_or(owner);
    let key = db
        .read(|c| Ok(active_key(c, &business)))??
        .ok_or_else(|| OpsError::conflict("No recovery code was set up on this computer."))?;
    open_with_passphrase(&normalise(code), &key.sealed, &context_of(&business))
        .map_err(|_| wrong_code())?;
    let hash = password::hash(new_password).map_err(weak)?;
    let id = random_id()?;
    let connected: Option<bool> = db.read(|c| {
        c.query_row(
            "SELECT status='active' FROM sync_connection WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()
    })?;
    let change = |tx: &rusqlite::Transaction<'_>| -> Result<()> {
        tx.execute(
            "UPDATE app_user SET password_hash=?3,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE business_id=?1 AND id=?2",
            params![business, owner, hash],
        )?;
        tx.execute(
            "UPDATE user_auth SET auth_epoch=auth_epoch+1,failed_attempts=0,locked_until=0 WHERE business_id=?1 AND user_id=?2",
            params![business, owner],
        )?;
        Ok(())
    };
    if connected == Some(false) {
        // This copy may not add events, so there is nothing to append to.
        return db.replicate(change);
    }
    db.transaction(|tx| -> Result<()> {
        change(tx)?;
        append_event(tx, &id, &business, &owner, "recovery.password_reset", None)
    })
}

/// Records an event when nobody is signed in. The code proves the owner.
pub(crate) fn append_event(
    connection: &Connection,
    id: &str,
    business: &str,
    owner: &str,
    action: &str,
    after: Option<serde_json::Value>,
) -> Result<()> {
    let (device, branch, now): (String, String, String) = connection
        .query_row(
            "SELECT d.id,d.branch_id,strftime('%Y-%m-%dT%H:%M:%fZ','now') FROM device d
             JOIN branch b ON b.business_id=d.business_id AND b.id=d.branch_id
             WHERE d.business_id=?1 AND d.status='active'
             ORDER BY d.id IS NOT (SELECT device_id FROM sync_connection WHERE id=1),
                      CASE WHEN b.code='MAIN' THEN 0 ELSE 1 END, b.id LIMIT 1",
            [business],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(RecoveryError::from)?;
    audit::append(
        connection,
        &audit::Entry {
            id,
            business_id: business,
            branch_id: Some(&branch),
            device_id: &device,
            actor_user_id: owner,
            action,
            entity_type: "business",
            entity_id: Some(business),
            occurred_at: &now,
            reason: None,
            before_json: None,
            after_json: after.map(|v| v.to_string()),
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_long_random_and_forgiving_to_type() {
        let code = generate().unwrap();
        assert_eq!(code.len(), 39);
        assert_eq!(normalise(&code).len(), LENGTH);
        assert_ne!(*code, *generate().unwrap());
        assert_eq!(*normalise(" ab1o-il0 "), "AB10110");
        assert!(normalise(&code).bytes().all(|b| ALPHABET.contains(&b)));
    }
}
