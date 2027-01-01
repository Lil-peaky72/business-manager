//! Sign-in accounts for employees: who may sign in, with which roles.
//!
//! The owner is above everyone. Branches are optional: each has a manager, chosen
//! by the owner, who looks after the employees of that branch and no others.
//! Whoever holds the `role.assign` permission for the whole business may do it
//! for everyone. Nobody can give, or take over, more than they have themselves.
//!
//! On the same computer the first password is temporary: the employee must
//! replace it before anything else works, so nobody else knows it. Someone who
//! works on another computer gets an invitation instead, and no password.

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
    /// Needed for a new account, except for someone who signs in on the computer
    /// of another branch. For an existing account, `None` keeps the password.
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

fn bad_login() -> OpsError {
    OpsError::invalid(
        "login",
        "Use 3 to 64 letters, digits, dots, hyphens or underscores.",
    )
}

fn refused(message: &str) -> OpsError {
    OpsError::Denied {
        permission: "role.assign".to_owned(),
        message: message.to_owned(),
    }
}

/// The branches whose employees this person looks after; `None` for everyone.
fn looks_after(session: &Session<'_>) -> Result<Option<Vec<String>>> {
    let (all, branches) = session.branches_with(&["role.assign"]);
    if all {
        return Ok(None);
    }
    let branches: Vec<String> = serde_json::from_str(&branches).expect("own list");
    if branches.is_empty() {
        session.require("role.assign", Scope::Business)?;
    }
    Ok(Some(branches))
}

/// Refuses roles that reach further than their giver, who may be in charge of
/// some branches only.
fn within_branches(
    session: &Session<'_>,
    branches: &[String],
    roles: &[(String, Option<String>)],
) -> Result<()> {
    let mut statement = session.connection().prepare(
        "SELECT permission_code FROM role_permission WHERE business_id=?1 AND role_id=?2",
    )?;
    for (role, branch) in roles {
        let Some(branch) = branch.as_ref().filter(|b| branches.contains(b)) else {
            return Err(refused(
                "Only the owner can change someone who works for other branches too.",
            ));
        };
        let codes = statement
            .query_map(params![session.business_id, role], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if codes.iter().any(|code| code == "role.assign") {
            return Err(refused("Only the owner chooses who manages a branch."));
        }
        if let Some(code) = codes
            .iter()
            .find(|code| !session.allows(code, Scope::Branch(branch)))
        {
            return Err(OpsError::denied(code));
        }
    }
    Ok(())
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

/// `None` for everyone, otherwise the employees of those branches.
fn load(
    session: &Session<'_>,
    employee_id: Option<&str>,
    branches: Option<&[String]>,
) -> Result<Vec<Account>> {
    let branches = branches.map(|list| serde_json::to_string(list).expect("strings serialise"));
    let mut statement = session.connection().prepare(
        "SELECT e.id,u.id,u.login,u.status='active' AND e.status='active',u.password_hash<>?3,a.must_change,a.last_sign_in_at
         FROM employee e
         JOIN app_user u ON u.business_id=e.business_id AND u.id=e.linked_user_id
         JOIN user_auth a ON a.business_id=u.business_id AND a.user_id=u.id
         WHERE e.business_id=?1 AND (?2 IS NULL OR e.id=?2)
           AND (?4 IS NULL OR e.home_branch_id IN (SELECT value FROM json_each(?4))) ORDER BY lower(e.full_name),e.id",
    )?;
    let mut accounts = statement
        .query_map(
            params![session.business_id, employee_id, NO_PASSWORD, branches],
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
        let branches = looks_after(session)?;
        load(session, None, branches.as_deref())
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
    context::read(db, actor, |session| looks_after(session).map(|_| ()))?;
    let login = normalise_login(&input.login).map_err(|_| bad_login())?;
    let hash = input.temporary_password.as_ref().map(hash).transpose()?;
    let fresh_ids: Vec<String> = (0..=input.roles.len())
        .map(|_| new_id().map_err(storage))
        .collect::<Result<_>>()?;
    context::write(db, actor, "Change staff sign-in", |session| {
        store_account(session, input, &login, hash.as_deref(), &fresh_ids)
    })
}

fn wanted_json(roles: &[RoleChoice]) -> String {
    json!(
        roles
            .iter()
            .map(|r| json!([r.role_id, r.branch_id]))
            .collect::<Vec<_>>()
    )
    .to_string()
}

fn store_account(
    session: &Session<'_>,
    input: &AccountInput,
    login: &str,
    hash: Option<&str>,
    fresh_ids: &[String],
) -> Result<Account> {
    let branches = looks_after(session)?;
    let connection = session.connection();
    let employee: Option<(String, String, Option<String>, Option<String>)> = connection
        .query_row(
            "SELECT full_name,status,linked_user_id,home_branch_id FROM employee WHERE business_id=?1 AND id=?2",
            params![session.business_id, input.employee_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let (name, status, linked, home) = employee.ok_or(OpsError::NotFound("employee"))?;
    if status != "active" {
        return Err(OpsError::conflict("Reactivate this employee first."));
    }
    let mut wanted = input.roles.clone();
    if let Some([only]) = branches.as_deref() {
        // Someone in charge of one branch gives roles there, and need not say so.
        for choice in &mut wanted {
            choice.branch_id.get_or_insert_with(|| only.clone());
        }
    }
    let roles = choices(session, &wanted)?;
    let existing = linked.is_some();
    let held = match &linked {
        Some(user) => {
            guard_target(session, user)?;
            roles_of(session, user)?
        }
        None => Vec::new(),
    };
    let touched = roles
        .iter()
        .map(|r| (r.role_id.clone(), r.branch_id.clone()))
        .chain(
            held.iter()
                .map(|r| (r.role_id.clone(), r.branch_id.clone())),
        );
    match &branches {
        None => within_reach(session, &touched.map(|(role, _)| role).collect::<Vec<_>>())?,
        Some(list) => {
            if !home.as_ref().is_some_and(|home| list.contains(home)) {
                return Err(refused("This employee belongs to another branch."));
            }
            within_branches(session, list, &touched.collect::<Vec<_>>())?;
        }
    }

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
            // Whoever works on another branch's computer chooses a password there.
            let elsewhere = session.is_connected()
                && home
                    .as_ref()
                    .is_some_and(|home| *home != session.device_branch_id);
            if hash.is_none() && !elsewhere {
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
    if let Some(hash) = hash {
        set_password(
            connection,
            &session.business_id,
            &user,
            hash,
            true,
            &session.now,
        )?;
    }
    // What stays the same is left alone. What goes is recorded, so that every
    // branch takes it away.
    connection.execute(
        "INSERT INTO user_role_removal(id,business_id,user_id,removed_at)
         SELECT ur.id,ur.business_id,ur.user_id,?4 FROM user_role ur
         WHERE ur.business_id=?1 AND ur.user_id=?2 AND NOT EXISTS (
           SELECT 1 FROM json_each(?3) j WHERE j.value->>0=ur.role_id AND j.value->>1 IS ur.scope_branch_id)",
        params![session.business_id, user, wanted_json(&roles), session.now],
    )?;
    let kept = roles_of(session, &user)?;
    let new_roles = roles.iter().filter(|c| {
        !kept
            .iter()
            .any(|k| k.role_id == c.role_id && k.branch_id == c.branch_id)
    });
    for (choice, id) in new_roles.zip(&fresh_ids[1..]) {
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
    load(session, Some(&input.employee_id), None)?
        .pop()
        .ok_or(OpsError::NotFound("account"))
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

/// What a branch manager is called, unless the owner renames the role.
pub const BRANCH_MANAGER: &str = "Branch Manager";

/// Only the owner decides what roles allow and which branches there are.
const NOT_FOR_MANAGERS: &str =
    "'role.create','role.manage','role.view','branch.create','sync.resolve'";

/// The role for the manager of a branch: everything, but only in that branch.
fn manager_role(session: &Session<'_>) -> Result<String> {
    let connection = session.connection();
    let found: Option<String> = connection
        .query_row(
            "SELECT id FROM role WHERE business_id=?1 AND name=?2 AND is_system=0",
            params![session.business_id, BRANCH_MANAGER],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(role) = found {
        return Ok(role);
    }
    let role = new_id().map_err(storage)?;
    connection.execute(
        "INSERT INTO role(id,business_id,name,is_system,created_at) VALUES (?1,?2,?3,0,?4)",
        params![role, session.business_id, BRANCH_MANAGER, session.now],
    )?;
    connection.execute(
        &format!(
            "INSERT INTO role_permission(business_id,role_id,permission_code)
             SELECT ?1,?2,code FROM permission_catalog WHERE code NOT IN ({NOT_FOR_MANAGERS})"
        ),
        params![session.business_id, role],
    )?;
    session.audit_event(
        "role.created",
        "role",
        Some(&role),
        Some(json!({"name": BRANCH_MANAGER})),
    )?;
    Ok(role)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagerInput {
    /// Someone who already works for the business; otherwise a new employee.
    pub employee_id: Option<String>,
    pub full_name: String,
    pub phone: Option<String>,
    pub login: String,
}

/// Puts someone at the head of a branch, as part of a larger change. They get no
/// password here: they choose one on the computer of their branch.
pub fn appoint_manager(
    session: &Session<'_>,
    branch_id: &str,
    input: &ManagerInput,
) -> Result<Account> {
    if !session.is_owner {
        return Err(refused("Only the owner chooses who manages a branch."));
    }
    let connection = session.connection();
    let employee_id = match &input.employee_id {
        Some(id) => {
            let changed = connection.execute(
                "UPDATE employee SET home_branch_id=?3,updated_at=?4 WHERE business_id=?1 AND id=?2 AND status='active'",
                params![session.business_id, id, branch_id, session.now],
            )?;
            if changed == 0 {
                return Err(OpsError::NotFound("employee"));
            }
            id.clone()
        }
        None => {
            let name = input.full_name.trim();
            if name.is_empty() || name.chars().count() > 160 {
                return Err(OpsError::invalid(
                    "fullName",
                    "Write the manager's full name.",
                ));
            }
            let phone = input
                .phone
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty());
            let id = new_id().map_err(storage)?;
            connection.execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE EXISTS(
                   SELECT 1 FROM employee WHERE business_id=?2 AND employee_number=printf('EMP-%03d',i)))
                 INSERT INTO employee(id,business_id,employee_number,full_name,phone,job_title,home_branch_id,status,created_at,updated_at)
                 SELECT ?1,?2,printf('EMP-%03d',max(i)),?3,?4,?5,?6,'active',?7,?7 FROM n",
                params![id, session.business_id, name, phone, BRANCH_MANAGER, branch_id, session.now],
            )?;
            session.audit_event(
                "employee.created",
                "employee",
                Some(&id),
                Some(json!({"full_name": name, "job_title": BRANCH_MANAGER})),
            )?;
            id
        }
    };
    let held = load(session, Some(&employee_id), None)?.pop();
    let mut roles: Vec<RoleChoice> = held
        .iter()
        .flat_map(|account| &account.roles)
        .map(|r| RoleChoice {
            role_id: r.role_id.clone(),
            branch_id: r.branch_id.clone(),
        })
        .collect();
    roles.push(RoleChoice {
        role_id: manager_role(session)?,
        branch_id: Some(branch_id.to_owned()),
    });
    let login = match &held {
        Some(account) => account.login.clone(),
        None => normalise_login(&input.login).map_err(|_| bad_login())?,
    };
    let ids: Vec<String> = (0..=roles.len())
        .map(|_| new_id().map_err(storage))
        .collect::<Result<_>>()?;
    let wanted = AccountInput {
        employee_id,
        login: login.clone(),
        temporary_password: None,
        roles,
    };
    store_account(session, &wanted, &login, None, &ids)
}

/// Someone with an invitation chooses a password on this computer. Who may ask is
/// for the caller to know. A manager invited to a branch is then in charge of its
/// computer.
pub fn accept_invitation(
    connection: &rusqlite::Connection,
    business_id: &str,
    branch_id: &str,
    user_id: &str,
    password_hash: &str,
) -> Result<String> {
    let found: Option<(String, bool)> = connection
        .query_row(
            "SELECT u.login, u.id IS NOT b.owner_user_id AND EXISTS(
                 SELECT 1 FROM user_role ur JOIN role_permission rp
                   ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
                 WHERE ur.business_id=u.business_id AND ur.user_id=u.id AND ur.scope_branch_id=?3
                   AND rp.permission_code='role.assign')
             FROM app_user u JOIN business b ON b.id=u.business_id
             WHERE u.business_id=?1 AND u.id=?2 AND u.status='active'
               AND NOT EXISTS (SELECT 1 FROM employee e WHERE e.business_id=u.business_id
                               AND e.linked_user_id=u.id AND e.status='inactive')",
            params![business_id, user_id, branch_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((login, manages)) = found else {
        return Err(OpsError::conflict(
            "This invitation is for someone who can no longer sign in. Ask the owner.",
        ));
    };
    connection.execute(
        "INSERT OR IGNORE INTO user_auth(business_id,user_id) VALUES (?1,?2)",
        params![business_id, user_id],
    )?;
    let now: String =
        connection.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |row| {
            row.get(0)
        })?;
    set_password(connection, business_id, user_id, password_hash, false, &now)?;
    if manages {
        context::put_in_charge(connection, user_id)?;
    }
    Ok(login)
}
