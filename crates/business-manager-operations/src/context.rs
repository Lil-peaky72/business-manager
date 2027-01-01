//! Who is acting, on which device, with which permissions — resolved from the
//! database inside the same transaction as the work.

use std::fmt::Write as _;

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::audit;
use crate::{OpsError, Result};

/// Where a permission must be held.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// A business-wide role assignment: shared records such as products and prices.
    Business,
    /// A business-wide assignment or one for this branch.
    Branch(&'a str),
    /// Any assignment, for reading shared records.
    Any,
}

pub struct Session<'c> {
    connection: &'c Connection,
    pub business_id: String,
    pub user_id: String,
    pub is_owner: bool,
    /// The owner, or the manager who set up this computer for a branch. Looks
    /// after its backups and licence, and has nobody above to approve things here.
    pub in_charge: bool,
    pub device_id: String,
    pub device_branch_id: String,
    pub number_prefix: String,
    pub currency: String,
    /// UTC, fixed for the whole operation.
    pub now: String,
    /// This computer's local calendar date.
    pub today: String,
    /// `active`, `recovering` or `revoked` once connected to a central service.
    connection_status: Option<String>,
    writing: bool,
    grants: Vec<(String, Option<String>)>,
}

/// What the screen may offer. The backend still checks every operation.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyPermissions {
    pub is_owner: bool,
    pub in_charge: bool,
    /// Held for at least one branch.
    pub any: Vec<String>,
    /// Held business-wide.
    pub business_wide: Vec<String>,
    pub currency: String,
    pub today: String,
    /// Names of this person's roles.
    pub roles: Vec<String>,
}

impl<'c> Session<'c> {
    fn open(connection: &'c Connection, actor: &Actor) -> Result<Self> {
        let account: Option<(bool, String)> = connection
            .query_row(
                "SELECT b.owner_user_id IS u.id, b.currency
                 FROM business b JOIN app_user u ON u.business_id=b.id
                 WHERE b.id=?1 AND u.id=?2 AND b.status='active' AND u.status='active'
                   AND NOT EXISTS (SELECT 1 FROM employee e WHERE e.business_id=b.id
                                   AND e.linked_user_id=u.id AND e.status='inactive')",
                params![actor.business_id, actor.user_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((is_owner, currency)) = account else {
            return Err(OpsError::NotAuthenticated);
        };
        let connection_status: Option<String> = connection
            .query_row("SELECT status FROM sync_connection WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let in_charge = is_owner
            || (connection_status.is_some()
                && person_in_charge(connection)?.as_deref() == Some(&actor.user_id));
        let device: Option<(String, String, String)> = connection
            .query_row(
                "SELECT d.id, d.branch_id, d.number_prefix FROM device d
                 JOIN branch b ON b.business_id=d.business_id AND b.id=d.branch_id
                 WHERE d.business_id=?1 AND d.status='active' AND b.is_active=1
                 ORDER BY d.id IS NOT (SELECT device_id FROM sync_connection WHERE id=1),
                          CASE WHEN b.code='MAIN' THEN 0 ELSE 1 END, b.id LIMIT 1",
                [&actor.business_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((device_id, device_branch_id, number_prefix)) = device else {
            return Err(OpsError::Unavailable);
        };
        let (now, today): (String, String) = connection.query_row(
            "SELECT n, date(n,'localtime') FROM (SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now') AS n)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut statement = connection.prepare(
            "SELECT DISTINCT rp.permission_code, ur.scope_branch_id
             FROM user_role ur JOIN role_permission rp
               ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
             LEFT JOIN branch b ON b.business_id=ur.business_id AND b.id=ur.scope_branch_id
             WHERE ur.business_id=?1 AND ur.user_id=?2
               AND (ur.scope_branch_id IS NULL OR b.is_active=1)",
        )?;
        let grants = statement
            .query_map(params![actor.business_id, actor.user_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Self {
            connection,
            business_id: actor.business_id.clone(),
            user_id: actor.user_id.clone(),
            is_owner,
            in_charge,
            device_id,
            device_branch_id,
            number_prefix,
            currency,
            now,
            today,
            connection_status,
            writing: false,
            grants,
        })
    }

    pub fn connection(&self) -> &'c Connection {
        self.connection
    }

    pub fn allows(&self, permission: &str, scope: Scope<'_>) -> bool {
        self.is_owner
            || self.grants.iter().any(|(code, branch)| {
                code == permission
                    && match (scope, branch) {
                        (Scope::Any, _) | (_, None) => true,
                        (Scope::Business, Some(_)) => false,
                        (Scope::Branch(wanted), Some(held)) => wanted == held,
                    }
            })
    }

    /// For what concerns this computer and not the business: its backups, its
    /// licence, and bringing it back after a repair.
    pub fn require_in_charge(&self) -> Result<()> {
        if self.in_charge {
            Ok(())
        } else {
            Err(OpsError::Denied {
                permission: "owner".to_owned(),
                message: "Only the owner, or the manager of this branch, can do this.".to_owned(),
            })
        }
    }

    /// Whether this computer shares records with others through a central service.
    pub fn is_connected(&self) -> bool {
        self.connection_status.is_some()
    }

    /// The only branch whose money is kept on this computer, once each branch has
    /// its own. The accounts of the others are here without what moved them.
    pub(crate) fn money_branch(&self) -> Option<&str> {
        self.is_connected().then_some(&self.device_branch_id[..])
    }

    /// Marks the session as changing records, which a computer being restored or
    /// cut off by the owner may not do.
    fn for_writing(mut self) -> Result<Self> {
        match self.connection_status.as_deref() {
            Some("recovering") => Err(OpsError::conflict(
                "This computer was restored from a backup. Finish the recovery before recording anything new.",
            )),
            Some("revoked") => Err(OpsError::conflict(
                "This computer was disconnected from the business. Its records can still be read and exported.",
            )),
            _ => {
                self.writing = true;
                Ok(self)
            }
        }
    }

    pub fn require(&self, permission: &str, scope: Scope<'_>) -> Result<()> {
        // Each branch's stock and cash have one writing computer (ADR-04).
        if let Scope::Branch(branch) = scope
            && self.writing
            && self.is_connected()
            && branch != self.device_branch_id
        {
            return Err(OpsError::conflict(
                "This computer records only for its own branch. Use the computer of the other branch.",
            ));
        }
        if self.allows(permission, scope) {
            Ok(())
        } else {
            Err(OpsError::denied(permission))
        }
    }

    /// `(true, _)` means every branch; otherwise the JSON list of permitted branches.
    pub fn branches_with(&self, permissions: &[&str]) -> (bool, String) {
        let mut all = self.is_owner;
        let mut branches: Vec<&str> = Vec::new();
        for (code, branch) in &self.grants {
            if permissions.contains(&code.as_str()) {
                match branch {
                    None => all = true,
                    Some(id) => branches.push(id),
                }
            }
        }
        (
            all,
            serde_json::to_string(&branches).expect("strings serialise"),
        )
    }

    /// Like [`Self::branches_with`], but only branches where every permission is held.
    pub(crate) fn branches_with_all(&self, permissions: &[&str]) -> (bool, String) {
        let mut common: Option<Vec<String>> = None;
        for permission in permissions {
            let (all, branches) = self.branches_with(&[permission]);
            if all {
                continue;
            }
            let held: Vec<String> = serde_json::from_str(&branches).expect("own list");
            common = Some(match common {
                None => held,
                Some(so_far) => so_far.into_iter().filter(|b| held.contains(b)).collect(),
            });
        }
        match common {
            None => (true, "[]".to_owned()),
            Some(list) => (
                false,
                serde_json::to_string(&list).expect("strings serialise"),
            ),
        }
    }

    pub fn permissions(&self) -> Result<MyPermissions> {
        let mut any: Vec<String>;
        let mut business_wide: Vec<String>;
        if self.is_owner {
            let mut statement = self
                .connection
                .prepare("SELECT code FROM permission_catalog ORDER BY code")?;
            any = statement
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            business_wide = any.clone();
        } else {
            any = self.grants.iter().map(|(code, _)| code.clone()).collect();
            business_wide = self
                .grants
                .iter()
                .filter(|(_, branch)| branch.is_none())
                .map(|(code, _)| code.clone())
                .collect();
        }
        any.sort();
        any.dedup();
        business_wide.sort();
        business_wide.dedup();
        Ok(MyPermissions {
            is_owner: self.is_owner,
            in_charge: self.in_charge,
            any,
            business_wide,
            currency: self.currency.clone(),
            today: self.today.clone(),
            roles: self
                .connection
                .prepare("SELECT DISTINCT r.name FROM user_role ur JOIN role r ON r.business_id=ur.business_id AND r.id=ur.role_id WHERE ur.business_id=?1 AND ur.user_id=?2 ORDER BY lower(r.name)")?
                .query_map(params![self.business_id, self.user_id], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
        })
    }

    /// A calendar date that really exists.
    pub fn check_date(&self, field: &'static str, date: &str) -> Result<()> {
        let real: bool = self.connection.query_row(
            "SELECT date(?1) IS ?1 AND length(?1)=10",
            [date],
            |row| row.get(0),
        )?;
        if real {
            Ok(())
        } else {
            Err(OpsError::invalid(field, "Enter a real date as YYYY-MM-DD."))
        }
    }

    /// A real date that is not in the future.
    pub(crate) fn past_date(&self, field: &'static str, date: &str) -> Result<String> {
        let date = date.trim();
        self.check_date(field, date)?;
        if date > self.today.as_str() {
            return Err(OpsError::invalid(field, "Choose today or an earlier date."));
        }
        Ok(date.to_owned())
    }

    /// Checks that both ends of a period are real dates in order.
    pub(crate) fn period(&self, from: &str, to: &str) -> Result<()> {
        self.check_date("dateFrom", from)?;
        self.check_date("dateTo", to)?;
        if from > to {
            return Err(OpsError::invalid(
                "dateTo",
                "The end date is before the start date.",
            ));
        }
        Ok(())
    }

    /// Trims an optional date range and checks that it is real and in order.
    pub(crate) fn optional_period(
        &self,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<(Option<String>, Option<String>)> {
        let clean = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_owned)
        };
        let (from, to) = (clean(from), clean(to));
        if let Some(from) = &from {
            self.check_date("dateFrom", from)?;
        }
        if let Some(to) = &to {
            self.check_date("dateTo", to)?;
        }
        if let (Some(from), Some(to)) = (&from, &to)
            && from > to
        {
            return Err(OpsError::invalid(
                "dateTo",
                "The end date is before the start date.",
            ));
        }
        Ok((from, to))
    }

    pub fn day_before(&self, date: &str) -> Result<String> {
        Ok(self
            .connection
            .query_row("SELECT date(?1,'-1 day')", [date], |row| row.get(0))?)
    }

    pub fn day_after(&self, date: &str) -> Result<String> {
        Ok(self
            .connection
            .query_row("SELECT date(?1,'+1 day')", [date], |row| row.get(0))?)
    }

    /// Records an event of another Rust service, such as sync or backup, in the
    /// same transaction as its change. No command lets a screen write one.
    pub fn audit_event(
        &self,
        action: &str,
        entity_type: &str,
        entity_id: Option<&str>,
        after: Option<Value>,
    ) -> Result<()> {
        self.audit(action, entity_type, entity_id, None, None, None, after)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn audit(
        &self,
        action: &str,
        entity_type: &str,
        entity_id: Option<&str>,
        branch_id: Option<&str>,
        reason: Option<&str>,
        before: Option<Value>,
        after: Option<Value>,
    ) -> Result<()> {
        let id = new_id()?;
        audit::append(
            self.connection,
            &audit::Entry {
                id: &id,
                business_id: &self.business_id,
                branch_id: Some(branch_id.unwrap_or(&self.device_branch_id)),
                device_id: &self.device_id,
                actor_user_id: &self.user_id,
                action,
                entity_type,
                entity_id,
                occurred_at: &self.now,
                reason: reason.filter(|r| !r.is_empty()),
                before_json: before.map(|v| v.to_string()),
                after_json: after.map(|v| v.to_string()),
            },
        )?;
        Ok(())
    }

    /// Returns the result of an identical earlier request, so a double click or a
    /// retry can never post twice. Reusing an id for anything else is refused.
    pub(crate) fn replay(
        &self,
        request_id: &str,
        payload: &impl Serialize,
    ) -> Result<Option<String>> {
        if !(8..=64).contains(&request_id.len())
            || !request_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(OpsError::invalid(
                "requestId",
                "This form expired. Reopen it and try again.",
            ));
        }
        let earlier: Option<(String, String, Vec<u8>, String)> = self
            .connection
            .query_row(
                "SELECT business_id,user_id,request_hash,result_json FROM command_receipt WHERE command_id=?1",
                [request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((business, user, hash, result)) = earlier else {
            return Ok(None);
        };
        if business != self.business_id || user != self.user_id || hash != request_hash(payload)? {
            return Err(OpsError::conflict(
                "This form was already submitted with different details. Reopen it to make a new entry.",
            ));
        }
        serde_json::from_str::<String>(&result)
            .map(Some)
            .map_err(|e| OpsError::Storage(e.to_string()))
    }

    pub(crate) fn remember(
        &self,
        request_id: &str,
        payload: &impl Serialize,
        result_id: &str,
    ) -> Result<()> {
        self.connection.execute(
            "INSERT INTO command_receipt
             (command_id,business_id,device_id,user_id,request_hash,result_json,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                request_id,
                self.business_id,
                self.device_id,
                self.user_id,
                request_hash(payload)?,
                serde_json::to_string(result_id).expect("strings serialise"),
                self.now
            ],
        )?;
        Ok(())
    }
}

fn request_hash(payload: &impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(payload).map_err(|e| OpsError::Storage(e.to_string()))?;
    Ok(Sha256::digest(bytes).to_vec())
}

pub(crate) fn new_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| OpsError::Storage("no random identifier".to_owned()))?;
    let mut id = String::with_capacity(32);
    for byte in bytes {
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

/// Runs a read with the caller's verified context.
pub fn read<T>(
    db: &Database,
    actor: &Actor,
    work: impl FnOnce(&Session<'_>) -> Result<T>,
) -> Result<T> {
    db.read(|connection| Ok(Session::open(connection, actor).and_then(|session| work(&session))))?
}

/// Runs one atomic change. A refused operation changes nothing, and the refusal
/// itself is then recorded in a separate transaction.
pub fn write<T>(
    db: &mut Database,
    actor: &Actor,
    operation: &str,
    work: impl FnOnce(&Session<'_>) -> Result<T>,
) -> Result<T> {
    let result = db.transaction(|tx| {
        let session = Session::open(tx, actor)?.for_writing()?;
        work(&session)
    });
    if let Err(OpsError::Denied { permission, .. }) = &result {
        // Best effort: failing to log must not turn a refusal into anything else.
        let _ = db.transaction(|tx| -> Result<()> {
            let session = Session::open(tx, actor)?.for_writing()?;
            session.audit(
                "access.denied",
                "permission",
                Some(permission),
                None,
                Some(operation),
                None,
                None,
            )
        });
    }
    result
}

/// Work inside a transaction that another trusted service already opened.
pub fn within<T>(
    connection: &Connection,
    actor: &Actor,
    work: impl FnOnce(&Session<'_>) -> Result<T>,
) -> Result<T> {
    work(&Session::open(connection, actor)?)
}

/// Where a branch's computer remembers who set it up. Never leaves it.
const IN_CHARGE: &str = "device.in_charge";

/// The branch manager who set up this computer. `None` where the owner did.
pub fn person_in_charge(connection: &Connection) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            [IN_CHARGE],
            |row| row.get(0),
        )
        .optional()
}

pub fn put_in_charge(connection: &Connection, user_id: &str) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
        [IN_CHARGE, user_id],
    )?;
    Ok(())
}

pub fn my_permissions(db: &Database, actor: &Actor) -> Result<MyPermissions> {
    read(db, actor, |session| session.permissions())
}

/// Trims and bounds a single-line field.
pub(crate) fn text(value: &str, field: &'static str, label: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(OpsError::invalid(field, format!("{label} is required.")));
    }
    optional_text(value, field, label, max)
}

pub(crate) fn optional_text(
    value: &str,
    field: &'static str,
    label: &str,
    max: usize,
) -> Result<String> {
    let value = value.trim();
    if value.chars().count() > max {
        return Err(OpsError::invalid(
            field,
            format!("{label} is limited to {max} characters."),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(OpsError::invalid(
            field,
            format!("{label} contains characters that cannot be used."),
        ));
    }
    Ok(value.to_owned())
}

/// Guards an edit made from a screen that may be out of date.
pub(crate) fn check_version(expected: i64, actual: i64) -> Result<()> {
    if expected == actual {
        Ok(())
    } else {
        Err(OpsError::conflict(
            "This record changed since you opened it. Reload and try again.",
        ))
    }
}

/// A trimmed, lower-case search term, or `None` when there is nothing to search for.
pub(crate) fn search_term(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}
