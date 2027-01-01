//! Connecting the first computer, inviting others, joining, and cutting one off.

use bm_core::actor::Actor;
use business_manager_db::{Database, outbox};
use business_manager_identity::password;
use business_manager_identity::staff::{self, ManagerInput};
use business_manager_operations::context::{self, Session};
use business_manager_operations::{OpsError, audit, locations};
use ed25519_dalek::VerifyingKey;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::client::Client;
use crate::engine;
use crate::wire::sha256_hex;
use crate::{Result, Store, SyncError, random_hex};

/// Short name of a device or service key, for people to compare.
pub fn device_key_id(public_key: &[u8]) -> String {
    sha256_hex(public_key)[..16].to_owned()
}

/// `BM1-{secret}-{service key id}`: a one-time secret and which service to trust.
/// `BM2-…` is for a person, on a computer that has already joined.
pub(crate) struct Code {
    pub secret: String,
    pub key_id: String,
}
const COMPUTER: &str = "BM1";
const PERSON: &str = "BM2";

fn wrong_place(message: &str) -> SyncError {
    SyncError::Refused {
        code: "wrong_place".into(),
        message: message.into(),
    }
}

pub(crate) fn parse_code(code: &str) -> Result<Code> {
    parse(code, COMPUTER)
}

fn parse(code: &str, wanted: &str) -> Result<Code> {
    let cleaned: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let mut parts = cleaned.split('-');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(kind @ (COMPUTER | PERSON)), Some(secret), Some(key_id), None)
            if secret.len() == 32 && key_id.len() == 16 =>
        {
            if kind != wanted {
                return Err(wrong_place(if kind == PERSON {
                    "This invitation is for the phone or computer that your branch already has. Use it there, on the sign-in page."
                } else {
                    "This invitation is for a new phone or computer, which has no business on it yet."
                }));
            }
            Ok(Code {
                secret: secret.to_lowercase(),
                key_id: key_id.to_lowercase(),
            })
        }
        _ => Err(SyncError::Refused {
            code: "invalid_code".into(),
            message: "That connection code is not complete. Copy it again.".into(),
        }),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServiceKey {
    public_key: String,
}

/// Fetches the service's key and checks it against the code the person was given.
pub(crate) fn trusted_key(client: &Client, code: &Code) -> Result<VerifyingKey> {
    let raw = client.unsigned_get("/v1/key")?;
    let found: ServiceKey = serde_json::from_slice(&raw).map_err(|_| SyncError::Untrusted)?;
    let bytes: [u8; 32] = hex::decode(found.public_key)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(SyncError::Untrusted)?;
    if device_key_id(&bytes) != code.key_id {
        return Err(SyncError::Untrusted);
    }
    VerifyingKey::from_bytes(&bytes).map_err(|_| SyncError::Untrusted)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Enrolled {
    pub business_id: String,
    pub device_id: String,
    pub branch_id: String,
    pub number_prefix: String,
    pub epoch: i64,
    /// For whom a new computer was invited.
    #[serde(default)]
    pub user_id: Option<String>,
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

/// Connects this computer, which already holds the business, with a code from
/// whoever runs the service. Everything recorded so far is queued for sending.
pub fn connect(
    store: &impl Store,
    actor: &Actor,
    client: &Client,
    server_url: &str,
    code: &str,
) -> Result<()> {
    let code = parse_code(code)?;
    let (device_id, body) = store.with(|db| {
        Ok(context::read(db, actor, |session| {
            require_owner(session)?;
            if session.is_connected() {
                return Err(OpsError::conflict("This computer is already connected."));
            }
            // After connecting, this computer may record only for its own branch.
            let other: Option<String> = session
                .connection()
                .query_row(
                    "SELECT b.name FROM branch b WHERE b.business_id=?1 AND b.id<>?2
                       AND (EXISTS(SELECT 1 FROM stock_movement m WHERE m.business_id=b.business_id AND m.branch_id=b.id)
                         OR EXISTS(SELECT 1 FROM cash_entry e WHERE e.business_id=b.business_id AND e.branch_id=b.id)) LIMIT 1",
                    params![session.business_id, session.device_branch_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(name) = other {
                return Err(OpsError::conflict(format!(
                    "{name} also keeps its records on this computer. Moving a branch to its own computer is not available yet."
                )));
            }
            let (name, epoch): (String, i64) = session.connection().query_row(
                "SELECT b.name,d.epoch FROM business b JOIN device d ON d.business_id=b.id WHERE b.id=?1 AND d.id=?2",
                params![session.business_id, session.device_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((
                session.device_id.clone(),
                json!({
                    "code": code.secret, "businessId": session.business_id, "businessName": name,
                    "deviceId": session.device_id, "branchId": session.device_branch_id,
                    "numberPrefix": session.number_prefix, "epoch": epoch, "publicKey": client.public_key(),
                }),
            ))
        })?)
    })?;
    let trusted = trusted_key(client, &code)?;
    let enrolled: Enrolled = client.call("POST", "/v1/enrol", &device_id, &body, &trusted)?;
    store.with(|db| {
        Ok(context::write(db, actor, "Connect to central service", |session| {
            require_owner(session)?;
            if enrolled.business_id != session.business_id || enrolled.device_id != session.device_id {
                return Err(OpsError::conflict("The service answered for a different business."));
            }
            insert_connection(session.connection(), &enrolled, server_url, &trusted)?;
            session.audit_event(
                "sync.connected",
                "device",
                Some(&session.device_id),
                Some(json!({"service": server_url, "serviceKey": device_key_id(trusted.as_bytes())})),
            )?;
            outbox::baseline(session.connection())?;
            Ok(())
        })?)
    })
}

pub(crate) fn insert_connection(
    connection: &rusqlite::Connection,
    enrolled: &Enrolled,
    server_url: &str,
    trusted: &VerifyingKey,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO sync_connection(id,business_id,device_id,epoch,server_url,server_key,enrolled_at)
         VALUES (1,?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![enrolled.business_id, enrolled.device_id, enrolled.epoch, server_url.trim().trim_end_matches('/'),
            trusted.as_bytes().to_vec()],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    /// Shown once. It works once, until it expires.
    pub code: String,
    pub branch_name: String,
    /// For whom it is, and the username they will sign in with.
    pub person: String,
    pub login: String,
    pub expires_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchInput {
    /// A branch that has no computer and no records yet; otherwise a new one.
    pub branch_id: Option<String>,
    pub name: String,
    /// Starts the branch's document numbers.
    pub number_prefix: String,
    pub manager: ManagerInput,
}

/// Opens a branch: the branch itself, its manager, and the invitation with which
/// the manager sets up the branch's own phone or computer. All of it or nothing.
pub fn open_branch(store: &impl Store, actor: &Actor, input: &BranchInput) -> Result<Invitation> {
    let secret = random_hex(16)?;
    let new_device = random_hex(16)?;
    store.with(|db| {
        Ok(context::write(db, actor, "Open a branch", |session| {
            require_owner(session)?;
            let prefix = input.number_prefix.trim().to_uppercase();
            if !(2..=12).contains(&prefix.len()) || !prefix.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(OpsError::invalid(
                    "numberPrefix",
                    "Use 2 to 12 letters and digits to start this branch's document numbers.",
                ));
            }
            let (trusted, expires_at) = invitation_basis(session)?;
            let branch = match &input.branch_id {
                Some(id) => active_branch(session, id)?,
                None => {
                    let made = locations::add_branch(session, &prefix, &input.name)?;
                    (made.id, made.name)
                }
            };
            if branch.0 == session.device_branch_id {
                return Err(OpsError::conflict(
                    "This branch already has a computer. A branch's stock and cash are kept by one computer.",
                ));
            }
            locations::add_first_location(session, &branch.0, "Shop")?;
            let manager = staff::appoint_manager(session, &branch.0, &input.manager)?;
            outbox::command(
                session.connection(),
                "device.invited",
                &session.user_id,
                &json!({
                    "codeHash": sha256_hex(secret.as_bytes()), "deviceId": new_device, "branchId": branch.0,
                    "numberPrefix": prefix, "expiresAt": expires_at, "userId": manager.user_id,
                }),
            )?;
            session.audit_event(
                "sync.computer_invited",
                "branch",
                Some(&branch.0),
                Some(json!({"prefix": prefix, "expires": expires_at, "username": manager.login})),
            )?;
            Ok(Invitation {
                code: format!("{COMPUTER}-{secret}-{trusted}"),
                branch_name: branch.1,
                person: name_of(session, &manager.user_id)?,
                login: manager.login,
                expires_at,
            })
        })?)
    })
}

/// Lets one person choose a password on the computer that a branch already has:
/// a new employee, someone who forgot theirs, or the owner.
pub fn invite_person(
    store: &impl Store,
    actor: &Actor,
    user_id: Option<&str>,
    branch_id: &str,
) -> Result<Invitation> {
    let secret = random_hex(16)?;
    store.with(|db| {
        Ok(context::write(db, actor, "Invite a person", |session| {
            require_owner(session)?;
            let user_id = user_id.unwrap_or(&session.user_id);
            let (trusted, expires_at) = invitation_basis(session)?;
            let (branch_id, branch_name) = active_branch(session, branch_id)?;
            if branch_id == session.device_branch_id {
                return Err(OpsError::conflict(
                    "Someone who signs in on this computer gets a temporary password here instead.",
                ));
            }
            let login: String = session
                .connection()
                .query_row(
                    "SELECT login FROM app_user WHERE business_id=?1 AND id=?2 AND status='active'",
                    params![session.business_id, user_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(OpsError::NotFound("account"))?;
            outbox::command(
                session.connection(),
                "person.invited",
                &session.user_id,
                &json!({
                    "codeHash": sha256_hex(secret.as_bytes()), "branchId": branch_id,
                    "userId": user_id, "expiresAt": expires_at,
                }),
            )?;
            session.audit_event(
                "sync.person_invited",
                "branch",
                Some(&branch_id),
                Some(json!({"username": login, "expires": expires_at})),
            )?;
            Ok(Invitation {
                code: format!("{PERSON}-{secret}-{trusted}"),
                branch_name,
                person: name_of(session, user_id)?,
                login,
                expires_at,
            })
        })?)
    })
}

/// Which service to trust, and until when an invitation made now works.
fn invitation_basis(
    session: &Session<'_>,
) -> business_manager_operations::Result<(String, String)> {
    let service_key: Vec<u8> = session
        .connection()
        .query_row(
            "SELECT server_key FROM sync_connection WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| OpsError::conflict("Connect this computer to the service first."))?;
    let expires_at = session.connection().query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now','+1 day')",
        [],
        |row| row.get(0),
    )?;
    Ok((device_key_id(&service_key), expires_at))
}

fn active_branch(
    session: &Session<'_>,
    branch_id: &str,
) -> business_manager_operations::Result<(String, String)> {
    session
        .connection()
        .query_row(
            "SELECT id,name FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1",
            params![session.business_id, branch_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or(OpsError::NotFound("branch"))
}

fn name_of(session: &Session<'_>, user_id: &str) -> business_manager_operations::Result<String> {
    Ok(session.connection().query_row(
        "SELECT display_name FROM app_user WHERE business_id=?1 AND id=?2",
        params![session.business_id, user_id],
        |row| row.get(0),
    )?)
}

/// Cuts a computer off. It takes effect when the service receives this.
pub fn revoke_device(
    store: &impl Store,
    actor: &Actor,
    device_id: &str,
    reason: &str,
) -> Result<()> {
    store.with(|db| {
        Ok(context::write(
            db,
            actor,
            "Disconnect a computer",
            |session| {
                require_owner(session)?;
                if device_id == session.device_id {
                    return Err(OpsError::conflict(
                        "Use another computer to disconnect this one.",
                    ));
                }
                let reason = reason.trim();
                if reason.is_empty() {
                    return Err(OpsError::invalid("reason", "Give a reason."));
                }
                outbox::command(
                    session.connection(),
                    "device.revoked",
                    &session.user_id,
                    &json!({"deviceId": device_id, "reason": reason}),
                )?;
                session.audit_event(
                    "sync.computer_revoked",
                    "device",
                    Some(device_id),
                    Some(json!({"reason": reason})),
                )
            },
        )?)
    })
}

pub struct JoinRequest<'a> {
    pub server_url: &'a str,
    pub code: &'a str,
    /// Passwords never travel, so whoever was invited chooses one here.
    pub password: &'a str,
}

fn checked_hash(chosen: &str) -> Result<String> {
    let weak = |_| OpsError::invalid("password", "Choose a password of at least 12 characters.");
    password::check_policy(chosen).map_err(weak)?;
    Ok(password::hash(chosen).map_err(weak)?)
}

/// Sets up a computer that holds no business yet, for the branch and the person
/// it was invited for. Returns the username to sign in with.
pub fn join(store: &impl Store, client: &Client, request: &JoinRequest<'_>) -> Result<String> {
    let code = parse_code(request.code)?;
    let empty: bool = store.with(|db| {
        Ok(db.read(|c| {
            c.query_row("SELECT NOT EXISTS(SELECT 1 FROM business)", [], |row| {
                row.get(0)
            })
        })?)
    })?;
    if !empty {
        return Err(OpsError::conflict("This computer already holds a business.").into());
    }
    let hash = checked_hash(request.password)?;
    let trusted = trusted_key(client, &code)?;
    let enrolled: Enrolled = client.call(
        "POST",
        "/v1/join",
        "",
        &json!({"code": code.secret, "publicKey": client.public_key()}),
        &trusted,
    )?;
    let Some(person) = enrolled.user_id.clone() else {
        return Err(SyncError::Refused {
            code: "old_invitation".into(),
            message: "This invitation was made by an older version. Update the main computer and its central service, then make a new one.".into(),
        });
    };
    let shared = engine::fetch_shared(client, &enrolled.device_id, &trusted)?;
    store.with(|db| {
        set_up(
            db,
            &enrolled,
            &person,
            &trusted,
            request.server_url,
            &hash,
            &shared,
        )
    })
}

fn set_up(
    db: &mut Database,
    enrolled: &Enrolled,
    person: &str,
    trusted: &VerifyingKey,
    server_url: &str,
    password_hash: &str,
    shared: &engine::Shared,
) -> Result<String> {
    let business = &enrolled.business_id;
    let login = db.replicate(|tx| -> Result<String> {
        for event in &shared.events {
            engine::apply_shared(tx, business, event)?;
        }
        engine::hold_orphans(tx, business)?;
        tx.execute(
            "INSERT INTO device(id,business_id,branch_id,kind,number_prefix,epoch,created_at,updated_at)
             VALUES (?1,?2,?3,'hub',?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            params![enrolled.device_id, business, enrolled.branch_id, enrolled.number_prefix, enrolled.epoch],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO user_auth(business_id,user_id) SELECT business_id,id FROM app_user",
            [],
        )?;
        tx.execute(
            "INSERT INTO owner_bootstrap(id,business_id,user_id) SELECT 1,id,owner_user_id FROM business WHERE id=?1",
            [business],
        )?;
        // The owner gets no password here, and can come with an invitation too.
        let login = staff::accept_invitation(tx, business, &enrolled.branch_id, person, password_hash)?;
        engine::save_cursor(tx, business, shared.position)?;
        insert_connection(tx, enrolled, server_url, trusted)?;
        Ok(login)
    })?;
    // From here changes are queued like any other, starting with this branch's accounts.
    db.transaction(|tx| -> Result<()> {
        tx.execute(
            "INSERT INTO money_account(id,business_id,branch_id,name,kind,is_default,created_at,updated_at)
             SELECT lower(hex(randomblob(16))),?1,?2,k.column1,k.column2,1,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now')
             FROM (VALUES ('Cash','cash'),('Bank','bank'),('Mobile money','mobile_money')) k",
            params![business, enrolled.branch_id],
        )?;
        let now: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |row| row.get(0))?;
        audit::append(
            tx,
            &audit::Entry {
                id: &random_hex(16)?,
                business_id: business,
                branch_id: Some(&enrolled.branch_id),
                device_id: &enrolled.device_id,
                actor_user_id: person,
                action: "sync.joined",
                entity_type: "device",
                entity_id: Some(&enrolled.device_id),
                occurred_at: &now,
                reason: None,
                before_json: None,
                after_json: Some(json!({"prefix": enrolled.number_prefix}).to_string()),
            },
        )?;
        Ok(())
    })?;
    Ok(login)
}

/// Someone with an invitation chooses a password on this computer, which has
/// already joined. Returns the username to sign in with.
pub fn accept(store: &impl Store, client: &Client, code: &str, chosen: &str) -> Result<String> {
    let code = parse(code, PERSON)?;
    let hash = checked_hash(chosen)?;
    let link = store.with(|db| engine::link(db))?;
    if device_key_id(link.trusted.as_bytes()) != code.key_id {
        return Err(wrong_place("This invitation is for another business."));
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Accepted {
        user_id: String,
    }
    let accepted: Accepted = client.call(
        "POST",
        "/v1/person",
        &link.device_id,
        &json!({"code": code.secret}),
        &link.trusted,
    )?;
    // A new employee, or a new role, may not have arrived here yet.
    crate::sync_once(store, client)?;
    store.with(|db| {
        db.transaction(|tx| -> Result<String> {
            let (branch, now): (String, String) = tx.query_row(
                "SELECT branch_id,strftime('%Y-%m-%dT%H:%M:%fZ','now') FROM device WHERE business_id=?1 AND id=?2",
                params![link.business_id, link.device_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let login = staff::accept_invitation(tx, &link.business_id, &branch, &accepted.user_id, &hash)?;
            audit::append(
                tx,
                &audit::Entry {
                    id: &random_hex(16)?,
                    business_id: &link.business_id,
                    branch_id: Some(&branch),
                    device_id: &link.device_id,
                    actor_user_id: &accepted.user_id,
                    action: "employee.invitation_used",
                    entity_type: "user",
                    entity_id: Some(&accepted.user_id),
                    occurred_at: &now,
                    reason: None,
                    before_json: None,
                    after_json: Some(json!({"username": login}).to_string()),
                },
            )?;
            Ok(login)
        })
    })
}
