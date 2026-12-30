//! Sign-in accounts for employees: who may sign in, with which roles.
//!
//! The business decides everything here. The owner, or someone given the
//! `role.assign` permission for the whole business, adds an account for an
//! employee and chooses its roles. The first password is temporary: the employee
//! must replace it before anything else works, so nobody else knows it.
//!
//! Someone who is not the owner can neither give nor take over more than they
//! have themselves.

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::context::{self, Scope, Session};
use business_manager_operations::{OpsError, Result};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{IdentityError, Secret, new_id, normalise_login, password};

/// What a user record received from another computer holds instead of a password.
const NO_PASSWORD: &str = "!";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignedRole {
    pub role_id: String,
    pub role_name: String,
    /// `None` for every branch.
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub employee_id: String,
    pub user_id: String,
    pub login: String,
    /// The employee is active and so may sign in.
    pub active: bool,
    /// False on a computer where no password was set for this person yet.
    pub has_password: bool,
    pub must_change_password: bool,
    pub last_sign_in_at: Option<String>,
    pub roles: Vec<AssignedRole>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleChoice {
    pub role_id: String,
    pub branch_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountInput {
    pub employee_id: String,
    pub login: String,
    /// Needed for a new account. For an existing one, `None` keeps the password.
    pub temporary_password: Option<Secret>,
    pub roles: Vec<RoleChoice>,
}

fn storage(error: IdentityError) -> OpsError {
    OpsError::Storage(error.to_string())
}

fn hash(secret: &Secret) -> Result<String> {
    password::check_policy(&secret.0).map_err(|_| {
        OpsError::invalid(
            "temporaryPassword",
            format!("Use at least {} characters.", password::MIN_PASSWORD_CHARS),
        )
    })?;
    password::hash(&secret.0).map_err(storage)
}

fn manage(session: &Session<'_>) -> Result<()> {
    session.require("role.assign", Scope::Business)
}

/// Refuses a role that can do something its giver cannot.
fn within_reach(session: &Session<'_>, role_ids: &[String]) -> Result<()> {
    if session.is_owner {
        return Ok(());
    }
    let mut statement = session.connection().prepare(
        "SELECT permission_code FROM role_permission WHERE business_id=?1 AND role_id=?2",
    )?;
    for role in role_ids {
        let codes = statement
            .query_map(params![session.business_id, role], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(code) = codes
            .iter()
            .find(|code| !session.allows(code, Scope::Business))
        {
            return Err(OpsError::denied(code));
        }
    }
    Ok(())
}

fn roles_of(session: &Session<'_>, user_id: &str) -> Result<Vec<AssignedRole>> {
    let mut statement = session.connection().prepare(
        "SELECT r.id,r.name,b.id,b.name FROM user_role ur
         JOIN role r ON r.business_id=ur.business_id AND r.id=ur.role_id
         LEFT JOIN branch b ON b.business_id=ur.business_id AND b.id=ur.scope_branch_id
         WHERE ur.business_id=?1 AND ur.user_id=?2 ORDER BY lower(r.name),lower(b.name)",
    )?;
    let rows = statement.query_map(params![session.business_id, user_id], |row| {
        Ok(AssignedRole {
            role_id: row.get(0)?,
            role_name: row.get(1)?,
            branch_id: row.get(2)?,
            branch_name: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn load(session: &Session<'_>, employee_id: Option<&str>) -> Result<Vec<Account>> {
    let mut statement = session.connection().prepare(
        "SELECT e.id,u.id,u.login,u.status='active' AND e.status='active',u.password_hash<>?3,a.must_change,a.last_sign_in_at
         FROM employee e
         JOIN app_user u ON u.business_id=e.business_id AND u.id=e.linked_user_id
         JOIN user_auth a ON a.business_id=u.business_id AND a.user_id=u.id
         WHERE e.business_id=?1 AND (?2 IS NULL OR e.id=?2) ORDER BY lower(e.full_name),e.id",
    )?;
    let mut accounts = statement
        .query_map(
            params![session.business_id, employee_id, NO_PASSWORD],
            |row| {
                Ok(Account {
                    employee_id: row.get(0)?,
                    user_id: row.get(1)?,
                    login: row.get(2)?,
                    active: row.get(3)?,
                    has_password: row.get(4)?,
                    must_change_password: row.get(5)?,
                    last_sign_in_at: row.get(6)?,
                    roles: Vec::new(),
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for account in &mut accounts {
        account.roles = roles_of(session, &account.user_id)?;
    }
    Ok(accounts)
}

pub fn list_accounts(db: &Database, actor: &Actor) -> Result<Vec<Account>> {
    context::read(db, actor, |session| {
        manage(session)?;
        load(session, None)
    })
}

/// Checks each chosen role and branch, and removes repetitions.
fn choices(session: &Session<'_>, roles: &[RoleChoice]) -> Result<Vec<RoleChoice>> {
    let mut chosen: Vec<RoleChoice> = Vec::new();
    for choice in roles {
        let system: Option<bool> = session
            .connection()
            .query_row(
                "SELECT is_system FROM role WHERE business_id=?1 AND id=?2",
                params![session.business_id, choice.role_id],
                |row| row.get(0),
            )
            .optional()?;
        match system {
            None => return Err(OpsError::NotFound("role")),
            Some(true) => {
                return Err(OpsError::invalid(
                    "roles",
                    "The owner role cannot be given to an employee.",
                ));
            }
            Some(false) => {}
        }
        if let Some(branch) = &choice.branch_id {
            let exists: bool = session.connection().query_row(
                "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1)",
                params![session.business_id, branch],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(OpsError::NotFound("branch"));
            }
        }
        if !chosen.contains(choice) {
            chosen.push(choice.clone());
        }
    }
    // A role for every branch already covers the same role for one of them.
    let everywhere: Vec<String> = chosen
        .iter()
        .filter(|c| c.branch_id.is_none())
        .map(|c| c.role_id.clone())
        .collect();
    chosen.retain(|c| c.branch_id.is_none() || !everywhere.contains(&c.role_id));
    if chosen.is_empty() {
        return Err(OpsError::invalid("roles", "Choose at least one role."));
    }
    Ok(chosen)
}

/// Adds or changes the sign-in account of an active employee.
pub fn save_account(db: &mut Database, actor: &Actor, input: &AccountInput) -> Result<Account> {
    // Checked before the slow hashing, and again inside the transaction.
    context::read(db, actor, manage)?;
    let login = normalise_login(&input.login).map_err(|_| {
        OpsError::invalid(
            "login",
            "Use 3 to 64 letters, digits, dots, hyphens or underscores.",
        )
    })?;
    let hash = input.temporary_password.as_ref().map(hash).transpose()?;
    let fresh_ids: Vec<String> = (0..=input.roles.len())
        .map(|_| new_id().map_err(storage))
        .collect::<Result<_>>()?;
    context::write(db, actor, "Change staff sign-in", |session| {
        manage(session)?;
        let connection = session.connection();
        let employee: Option<(String, String, Option<String>)> = connection
            .query_row(
                "SELECT full_name,status,linked_user_id FROM employee WHERE business_id=?1 AND id=?2",
                params![session.business_id, input.employee_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (name, status, linked) = employee.ok_or(OpsError::NotFound("employee"))?;
        if status != "active" {
            return Err(OpsError::conflict("Reactivate this employee first."));
        }
        let roles = choices(session, &input.roles)?;
        let mut touched: Vec<String> = roles.iter().map(|r| r.role_id.clone()).collect();
        let existing = linked.is_some();
        if let Some(user) = &linked {
            guard_target(session, user)?;
            touched.extend(roles_of(session, user)?.into_iter().map(|r| r.role_id));
        }
        within_reach(session, &touched)?;

        let taken: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM app_user WHERE business_id=?1 AND login=?2 AND id IS NOT ?3)",
            params![session.business_id, login, linked],
            |row| row.get(0),
        )?;
        if taken {
            return Err(OpsError::invalid(
                "login",
                "Someone already uses this username.",
            ));
        }
        let user = match linked {
            Some(user) => {
                connection.execute(
                    "UPDATE app_user SET login=?3,display_name=?4,updated_at=?5 WHERE business_id=?1 AND id=?2",
                    params![session.business_id, user, login, name, session.now],
                )?;
                user
            }
            None => {
                let user = fresh_ids[0].clone();
                if hash.is_none() {
                    return Err(OpsError::invalid(
                        "temporaryPassword",
                        "Choose a first password for this employee.",
                    ));
                }
                connection.execute(
                    "INSERT INTO app_user(id,business_id,login,display_name,password_hash,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?6)",
                    params![user, session.business_id, login, name, NO_PASSWORD, session.now],
                )?;
                connection.execute(
                    "UPDATE employee SET linked_user_id=?3,updated_at=?4 WHERE business_id=?1 AND id=?2",
                    params![session.business_id, input.employee_id, user, session.now],
                )?;
                user
            }
        };
        if let Some(hash) = &hash {
            set_password(
                connection,
                &session.business_id,
                &user,
                hash,
                true,
                &session.now,
            )?;
        }
        connection.execute(
            "DELETE FROM user_role WHERE business_id=?1 AND user_id=?2",
            params![session.business_id, user],
        )?;
        for (choice, id) in roles.iter().zip(&fresh_ids[1..]) {
            connection.execute(
                "INSERT INTO user_role(id,business_id,user_id,role_id,scope_branch_id,created_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![id, session.business_id, user, choice.role_id, choice.branch_id, session.now],
            )?;
        }
        let given: Vec<_> = roles_of(session, &user)?
            .into_iter()
            .map(|r| match r.branch_name {
                Some(branch) => format!("{} ({branch})", r.role_name),
                None => r.role_name,
            })
            .collect();
        session.audit_event(
            if existing {
                "employee.sign_in_changed"
            } else {
                "employee.sign_in_added"
            },
            "employee",
            Some(&input.employee_id),
            Some(json!({"username": login, "roles": given, "newPassword": hash.is_some()})),
        )?;
        load(session, Some(&input.employee_id))?
            .pop()
            .ok_or(OpsError::NotFound("account"))
    })
}

/// Nobody changes the owner's account or their own through this service.
fn guard_target(session: &Session<'_>, user_id: &str) -> Result<()> {
    let owner: bool = session.connection().query_row(
        "SELECT owner_user_id IS ?2 FROM business WHERE id=?1",
        params![session.business_id, user_id],
        |row| row.get(0),
    )?;
    if owner || user_id == session.user_id {
        return Err(OpsError::conflict(
            "Your own sign-in cannot be changed here. Ask the owner.",
        ));
    }
    Ok(())
}

/// Stores a password and ends that person's open sessions.
pub(crate) fn set_password(
    connection: &rusqlite::Connection,
    business_id: &str,
    user_id: &str,
    hash: &str,
    must_change: bool,
    now: &str,
) -> rusqlite::Result<()> {
    // The trigger on app_user raises the epoch.
    connection.execute(
        "UPDATE app_user SET password_hash=?3,updated_at=?4 WHERE business_id=?1 AND id=?2",
        params![business_id, user_id, hash, now],
    )?;
    connection.execute(
        "UPDATE user_auth SET must_change=?3,failed_attempts=0,locked_until=0 WHERE business_id=?1 AND user_id=?2",
        params![business_id, user_id, must_change],
    )?;
    Ok(())
}

/// Records that someone replaced their own password.
pub(crate) fn password_changed(tx: &Transaction<'_>, actor: &Actor) -> Result<()> {
    context::within(tx, actor, |session| {
        session.audit_event(
            "employee.password_changed",
            "user",
            Some(&actor.user_id),
            None,
        )
    })
}
