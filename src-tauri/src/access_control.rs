//! Milestone 4 Phase A2: employee, role, permission and audit domain services.
//! This module has no dependency on the owner authentication implementation. Callers
//! must construct AccessActor from a trusted Rust-side session, never from webview input.

use bm_core::actor::Actor;
use business_manager_db::{Database, DatabaseError};
use business_manager_operations::audit;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessError {
    InvalidInput(&'static str),
    Unauthorized,
    NotFound,
    Conflict,
    LicenceEnded,
    Storage(String),
}

impl fmt::Display for AccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => write!(f, "invalid input: {message}"),
            Self::Unauthorized => write!(f, "permission denied"),
            Self::NotFound => write!(f, "record not found"),
            Self::Conflict => write!(f, "record conflicts with existing business data"),
            Self::LicenceEnded => write!(f, "The licence has ended."),
            Self::Storage(_) => write!(f, "local data operation failed"),
        }
    }
}
impl std::error::Error for AccessError {}
impl From<rusqlite::Error> for AccessError {
    fn from(value: rusqlite::Error) -> Self {
        match value {
            rusqlite::Error::SqliteFailure(ref error, _)
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Self::Conflict
            }
            other => Self::Storage(other.to_string()),
        }
    }
}
impl From<DatabaseError> for AccessError {
    fn from(value: DatabaseError) -> Self {
        Self::Storage(value.to_string())
    }
}

/// Construct only inside trusted Rust code after validating a local session.
/// The webview must never be allowed to choose these identity fields.
#[derive(Debug, Clone)]
pub struct AccessActor {
    pub business_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub device_id: String,
}

impl AccessActor {
    /// Build access context only from the authenticated Rust actor and the
    /// registered local device. The webview must never supply these values.
    pub fn from_authenticated_actor(
        database: &Database,
        actor: &Actor,
    ) -> Result<Self, AccessError> {
        let context = database.read(|connection| {
            connection.query_row(
                // Someone whose roles are all for other branches acts for one of
                // those, as long as one computer keeps every branch's records.
                "WITH here AS (
                   SELECT b.id AS branch_id, d.id AS device_id FROM branch b
                   JOIN device d ON d.business_id=b.business_id AND d.branch_id=b.id
                   WHERE b.business_id=?1 AND b.is_active=1 AND d.status='active'
                   ORDER BY d.id IS NOT (SELECT device_id FROM sync_connection WHERE id=1),
                            CASE WHEN b.code='MAIN' THEN 0 ELSE 1 END, b.id
                   LIMIT 1),
                 held AS (
                   SELECT ur.scope_branch_id AS branch_id FROM user_role ur
                   LEFT JOIN branch b ON b.business_id=ur.business_id AND b.id=ur.scope_branch_id
                   WHERE ur.business_id=?1 AND ur.user_id=?2
                     AND (ur.scope_branch_id IS NULL OR b.is_active=1))
                 SELECT CASE WHEN EXISTS(SELECT 1 FROM held)
                               AND NOT EXISTS(SELECT 1 FROM held WHERE branch_id IS NULL OR branch_id=here.branch_id)
                               AND NOT EXISTS(SELECT 1 FROM sync_connection)
                             THEN (SELECT min(branch_id) FROM held) ELSE here.branch_id END,
                        here.device_id FROM here",
                params![actor.business_id, actor.user_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        })?;
        Ok(Self {
            business_id: actor.business_id.clone(),
            user_id: actor.user_id.clone(),
            branch_id: Some(context.0),
            device_id: context.1,
        })
    }
}

#[derive(Debug, Clone)]
pub struct EmployeeInput {
    pub employee_number: String,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub job_title: Option<String>,
    pub home_branch_id: Option<String>,
    /// Optional link to an app_user provisioned by the authentication workstream.
    pub linked_user_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Employee {
    pub id: String,
    pub employee_number: String,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub job_title: Option<String>,
    pub home_branch_id: Option<String>,
    pub linked_user_id: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: String,
    pub name: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub code: String,
    pub label: String,
    pub description: String,
    pub sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRecord {
    pub id: String,
    pub actor_user_id: String,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub occurred_at: String,
    pub reason: Option<String>,
    pub before_json: Option<String>,
    pub after_json: Option<String>,
    pub hash_hex: String,
}

fn required(value: &str, min: usize, max: usize) -> bool {
    let trimmed = value.trim();
    trimmed.chars().count() >= min && trimmed.chars().count() <= max
}
fn optional_valid(value: Option<&str>, max: usize) -> bool {
    value.is_none_or(|v| !v.trim().is_empty() && v.trim().chars().count() <= max)
}
fn validate_employee(input: &EmployeeInput) -> Result<(), AccessError> {
    if !required(&input.employee_number, 1, 40) {
        return Err(AccessError::InvalidInput("employee number"));
    }
    if !required(&input.full_name, 1, 160) {
        return Err(AccessError::InvalidInput("employee name"));
    }
    if !optional_valid(input.phone.as_deref(), 40)
        || !optional_valid(input.email.as_deref(), 254)
        || !optional_valid(input.job_title.as_deref(), 100)
    {
        return Err(AccessError::InvalidInput("employee contact or job details"));
    }
    if input
        .email
        .as_deref()
        .is_some_and(|email| !email.contains('@'))
    {
        return Err(AccessError::InvalidInput("email address"));
    }
    Ok(())
}
fn normalized(value: &str) -> String {
    value.trim().to_owned()
}
fn normalized_optional(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn ensure_actor(
    tx: &Transaction<'_>,
    actor: &AccessActor,
    permission: &str,
) -> Result<bool, AccessError> {
    if !required(&actor.business_id, 1, 120)
        || !required(&actor.user_id, 1, 120)
        || !required(&actor.device_id, 1, 120)
    {
        return Err(AccessError::Unauthorized);
    }
    let owner: Option<(Option<String>, String, String)> = tx
        .query_row(
            "SELECT b.owner_user_id, b.status, u.status
             FROM business b JOIN app_user u ON u.business_id=b.id
             WHERE b.id=?1 AND u.id=?2",
            params![actor.business_id, actor.user_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((owner_id, business_status, user_status)) = owner else {
        return Err(AccessError::Unauthorized);
    };
    if business_status != "active" || user_status != "active" {
        return Err(AccessError::Unauthorized);
    }
    if let Some(branch_id) = actor.branch_id.as_deref() {
        let active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1)",
            params![actor.business_id, branch_id],
            |row| row.get(0),
        )?;
        if !active {
            return Err(AccessError::Unauthorized);
        }
    }
    let device_active: bool = tx.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM device d JOIN branch b
              ON b.business_id=d.business_id AND b.id=d.branch_id
            WHERE d.business_id=?1 AND d.id=?2 AND d.status='active' AND b.is_active=1
        )",
        params![actor.business_id, actor.device_id],
        |row| row.get(0),
    )?;
    if !device_active {
        return Err(AccessError::Unauthorized);
    }
    if owner_id.as_deref() == Some(actor.user_id.as_str()) {
        return Ok(true);
    }
    let allowed: bool = tx.query_row(
        "SELECT EXISTS(
            SELECT 1
            FROM user_role ur
            JOIN role_permission rp
              ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
            WHERE ur.business_id=?1 AND ur.user_id=?2
              AND (ur.scope_branch_id IS NULL OR ur.scope_branch_id=?3)
              AND rp.permission_code=?4
        )",
        params![
            actor.business_id,
            actor.user_id,
            actor.branch_id,
            permission
        ],
        |row| row.get(0),
    )?;
    if !allowed {
        return Err(AccessError::Unauthorized);
    }
    Ok(false)
}

fn ensure_target_branch(
    tx: &Transaction<'_>,
    actor: &AccessActor,
    permission: &str,
    branch_id: Option<&str>,
    is_owner: bool,
) -> Result<(), AccessError> {
    if let Some(branch) = branch_id {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1)",
            params![actor.business_id, branch],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(AccessError::NotFound);
        }
    }
    if !is_owner && !acts_for(tx, actor, permission, branch_id)? {
        return Err(AccessError::Unauthorized);
    }
    Ok(())
}

/// Whether someone who is not the owner looks after this branch's people.
/// Without a branch, an employee belongs to the main shop.
fn acts_for(
    connection: &rusqlite::Connection,
    actor: &AccessActor,
    permission: &str,
    branch_id: Option<&str>,
) -> Result<bool, AccessError> {
    if actor.branch_id.as_deref() == branch_id {
        return Ok(true);
    }
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM user_role ur JOIN role_permission rp
                  ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
                WHERE ur.business_id=?1 AND ur.user_id=?2 AND ur.scope_branch_id IS NULL
                  AND rp.permission_code=?5)
             OR (?3 IS NULL AND EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?4 AND code='MAIN'))",
        params![actor.business_id, actor.user_id, branch_id, actor.branch_id, permission],
        |row| row.get(0),
    )?)
}

fn employee_by_id(
    tx: &Transaction<'_>,
    business_id: &str,
    employee_id: &str,
) -> Result<Employee, AccessError> {
    tx.query_row(
        "SELECT id, employee_number, full_name, phone, email, job_title,
                home_branch_id, linked_user_id, status
         FROM employee WHERE business_id=?1 AND id=?2",
        params![business_id, employee_id],
        |row| {
            Ok(Employee {
                id: row.get(0)?,
                employee_number: row.get(1)?,
                full_name: row.get(2)?,
                phone: row.get(3)?,
                email: row.get(4)?,
                job_title: row.get(5)?,
                home_branch_id: row.get(6)?,
                linked_user_id: row.get(7)?,
                status: row.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or(AccessError::NotFound)
}

fn ensure_employee_scope(
    tx: &Transaction<'_>,
    actor: &AccessActor,
    permission: &str,
    employee: &Employee,
    is_owner: bool,
) -> Result<(), AccessError> {
    if is_owner {
        return Ok(());
    }
    // A branch manager answers to the owner, not to another manager.
    let manages: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM user_role ur JOIN role_permission rp
           ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
         WHERE ur.business_id=?1 AND ur.user_id=?2 AND rp.permission_code='role.assign')",
        params![actor.business_id, employee.linked_user_id],
        |row| row.get(0),
    )?;
    if !manages && acts_for(tx, actor, permission, employee.home_branch_id.as_deref())? {
        return Ok(());
    }
    Err(AccessError::Unauthorized)
}

fn employee_json(employee: &Employee) -> Result<serde_json::Value, AccessError> {
    serde_json::to_value(employee).map_err(|e| AccessError::Storage(e.to_string()))
}

fn append_audit(
    tx: &Transaction<'_>,
    actor: &AccessActor,
    audit_id: &str,
    action: &str,
    entity_type: &str,
    entity_id: Option<&str>,
    occurred_at: &str,
    reason: Option<&str>,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
) -> Result<(), AccessError> {
    let before_json = before
        .map(|v| serde_json::to_string(&v))
        .transpose()
        .map_err(|e| AccessError::Storage(e.to_string()))?;
    let after_json = after
        .map(|v| serde_json::to_string(&v))
        .transpose()
        .map_err(|e| AccessError::Storage(e.to_string()))?;
    audit::append(
        tx,
        &audit::Entry {
            id: audit_id,
            business_id: &actor.business_id,
            branch_id: actor.branch_id.as_deref(),
            device_id: &actor.device_id,
            actor_user_id: &actor.user_id,
            action,
            entity_type,
            entity_id,
            occurred_at,
            reason,
            before_json,
            after_json,
        },
    )?;
    Ok(())
}

pub struct AccessControl;

impl AccessControl {
    pub fn create_employee(
        db: &mut Database,
        actor: &AccessActor,
        employee_id: &str,
        audit_id: &str,
        input: &EmployeeInput,
        now: &str,
    ) -> Result<Employee, AccessError> {
        validate_employee(input)?;
        if !required(employee_id, 1, 120) || !required(audit_id, 1, 120) || !required(now, 10, 40) {
            return Err(AccessError::InvalidInput("employee identity or timestamp"));
        }
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "employee.create")?;
            ensure_target_branch(tx, actor, "employee.create", input.home_branch_id.as_deref(), owner)?;
            if let Some(user_id) = input.linked_user_id.as_deref() {
                let active: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM app_user WHERE business_id=?1 AND id=?2 AND status='active')",
                    params![actor.business_id, user_id],
                    |row| row.get(0),
                )?;
                if !active { return Err(AccessError::NotFound); }
            }
            tx.execute(
                "INSERT INTO employee
                 (id,business_id,employee_number,full_name,phone,email,job_title,home_branch_id,
                  linked_user_id,status,created_at,updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'active',?10,?10)",
                params![
                    employee_id, actor.business_id, normalized(&input.employee_number),
                    normalized(&input.full_name), normalized_optional(&input.phone),
                    normalized_optional(&input.email), normalized_optional(&input.job_title),
                    input.home_branch_id, input.linked_user_id, now
                ],
            )?;
            let employee = employee_by_id(tx, &actor.business_id, employee_id)?;
            append_audit(tx, actor, audit_id, "employee.created", "employee",
                Some(employee_id), now, None, None, Some(employee_json(&employee)?))?;
            Ok(employee)
        })
    }

    pub fn update_employee(
        db: &mut Database,
        actor: &AccessActor,
        employee_id: &str,
        audit_id: &str,
        input: &EmployeeInput,
        now: &str,
        reason: Option<&str>,
    ) -> Result<Employee, AccessError> {
        validate_employee(input)?;
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "employee.update")?;
            let before = employee_by_id(tx, &actor.business_id, employee_id)?;
            ensure_employee_scope(tx, actor, "employee.update", &before, owner)?;
            ensure_target_branch(
                tx,
                actor,
                "employee.update",
                input.home_branch_id.as_deref(),
                owner,
            )?;
            if let Some(user_id) = input.linked_user_id.as_deref() {
                let valid: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM app_user WHERE business_id=?1 AND id=?2)",
                    params![actor.business_id, user_id],
                    |row| row.get(0),
                )?;
                if !valid {
                    return Err(AccessError::NotFound);
                }
            }
            tx.execute(
                "UPDATE employee SET employee_number=?3,full_name=?4,phone=?5,email=?6,
                 job_title=?7,home_branch_id=?8,linked_user_id=?9,updated_at=?10
                 WHERE business_id=?1 AND id=?2",
                params![
                    actor.business_id,
                    employee_id,
                    normalized(&input.employee_number),
                    normalized(&input.full_name),
                    normalized_optional(&input.phone),
                    normalized_optional(&input.email),
                    normalized_optional(&input.job_title),
                    input.home_branch_id,
                    input.linked_user_id,
                    now
                ],
            )?;
            let after = employee_by_id(tx, &actor.business_id, employee_id)?;
            append_audit(
                tx,
                actor,
                audit_id,
                "employee.updated",
                "employee",
                Some(employee_id),
                now,
                reason,
                Some(employee_json(&before)?),
                Some(employee_json(&after)?),
            )?;
            Ok(after)
        })
    }

    /// The sign-in account of an employee, which an edit must keep.
    pub fn linked_user(
        db: &Database,
        actor: &AccessActor,
        employee_id: &str,
    ) -> Result<Option<String>, AccessError> {
        Ok(db.read(|connection| {
            connection
                .query_row(
                    "SELECT linked_user_id FROM employee WHERE business_id=?1 AND id=?2",
                    params![actor.business_id, employee_id],
                    |row| row.get(0),
                )
                .optional()
                .map(Option::flatten)
        })?)
    }

    pub fn set_employee_active(
        db: &mut Database,
        actor: &AccessActor,
        employee_id: &str,
        audit_id: &str,
        active: bool,
        now: &str,
        reason: Option<&str>,
    ) -> Result<Employee, AccessError> {
        db.transaction(|tx| {
            let permission = if active {
                "employee.reactivate"
            } else {
                "employee.deactivate"
            };
            let owner = ensure_actor(tx, actor, permission)?;
            let before = employee_by_id(tx, &actor.business_id, employee_id)?;
            ensure_employee_scope(tx, actor, permission, &before, owner)?;
            let next = if active { "active" } else { "inactive" };
            if before.status == next {
                return Ok(before);
            }
            if let Some(user_id) = before.linked_user_id.as_deref() {
                let is_owner: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM business WHERE id=?1 AND owner_user_id=?2)",
                    params![actor.business_id, user_id],
                    |row| row.get(0),
                )?;
                if is_owner {
                    return Err(AccessError::Unauthorized);
                }
                if active {
                    tx.execute(
                        "UPDATE app_user SET status='active',updated_at=?3
                         WHERE business_id=?1 AND id=?2 AND status='disabled'",
                        params![actor.business_id, user_id, now],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE app_user SET status='disabled',updated_at=?3
                         WHERE business_id=?1 AND id=?2 AND status='active'",
                        params![actor.business_id, user_id, now],
                    )?;
                }
            }
            tx.execute(
                "UPDATE employee SET status=?3,updated_at=?4 WHERE business_id=?1 AND id=?2",
                params![actor.business_id, employee_id, next, now],
            )?;
            let after = employee_by_id(tx, &actor.business_id, employee_id)?;
            append_audit(
                tx,
                actor,
                audit_id,
                if active {
                    "employee.reactivated"
                } else {
                    "employee.deactivated"
                },
                "employee",
                Some(employee_id),
                now,
                reason,
                Some(employee_json(&before)?),
                Some(employee_json(&after)?),
            )?;
            Ok(after)
        })
    }

    pub fn list_employees(
        db: &Database,
        actor: &AccessActor,
        include_inactive: bool,
    ) -> Result<Vec<Employee>, AccessError> {
        if !Self::has_permission(db, actor, "employee.view")? {
            return Err(AccessError::Unauthorized);
        }
        db.read(|connection| {
            let active_user: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM business b JOIN app_user u ON u.business_id=b.id
                 WHERE b.id=?1 AND u.id=?2 AND b.status='active' AND u.status='active')",
                params![actor.business_id, actor.user_id],
                |row| row.get(0),
            )?;
            if !active_user { return Err(rusqlite::Error::QueryReturnedNoRows); }
            let mut statement = connection.prepare(
                "SELECT id,employee_number,full_name,phone,email,job_title,home_branch_id,linked_user_id,status
                 FROM employee WHERE business_id=?1 AND (?2=1 OR status='active')
                 AND (EXISTS(SELECT 1 FROM business WHERE id=?1 AND owner_user_id=?4)
                      OR EXISTS(SELECT 1 FROM user_role ur JOIN role_permission rp
                           ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
                         WHERE ur.business_id=?1 AND ur.user_id=?4 AND ur.scope_branch_id IS NULL
                           AND rp.permission_code='employee.view')
                      OR home_branch_id=?3
                      OR (home_branch_id IS NULL AND EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?3 AND code='MAIN')))
                 ORDER BY full_name,id",
            )?;
            let rows = statement.query_map(
                params![actor.business_id, include_inactive, actor.branch_id, actor.user_id],
                |row| Ok(Employee {
                    id: row.get(0)?, employee_number: row.get(1)?, full_name: row.get(2)?,
                    phone: row.get(3)?, email: row.get(4)?, job_title: row.get(5)?,
                    home_branch_id: row.get(6)?, linked_user_id: row.get(7)?, status: row.get(8)?,
                }),
            )?;
            rows.collect()
        }).map_err(AccessError::from)
    }

    pub fn create_role(
        db: &mut Database,
        actor: &AccessActor,
        role_id: &str,
        audit_id: &str,
        name: &str,
        now: &str,
    ) -> Result<Role, AccessError> {
        if !required(role_id, 1, 120) || !required(name, 1, 80) {
            return Err(AccessError::InvalidInput("role identity or name"));
        }
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "role.create")?;
            if !owner && actor.branch_id.is_some() {
                return Err(AccessError::Unauthorized);
            }
            tx.execute(
                "INSERT INTO role(id,business_id,name,is_system,created_at) VALUES (?1,?2,?3,0,?4)",
                params![role_id, actor.business_id, normalized(name), now],
            )?;
            let role = Role {
                id: role_id.to_owned(),
                name: normalized(name),
                is_system: false,
            };
            append_audit(
                tx,
                actor,
                audit_id,
                "role.created",
                "role",
                Some(role_id),
                now,
                None,
                None,
                Some(serde_json::json!({"name": role.name})),
            )?;
            Ok(role)
        })
    }

    pub fn set_role_permissions(
        db: &mut Database,
        actor: &AccessActor,
        role_id: &str,
        audit_id: &str,
        permissions: &[String],
        now: &str,
        reason: Option<&str>,
    ) -> Result<(), AccessError> {
        let mut codes = permissions.to_vec();
        codes.sort();
        codes.dedup();
        if codes.iter().any(|code| !required(code, 1, 120)) {
            return Err(AccessError::InvalidInput("permission code"));
        }
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "role.manage")?;
            if !owner && actor.branch_id.is_some() { return Err(AccessError::Unauthorized); }
            let system: Option<bool> = tx.query_row(
                "SELECT is_system FROM role WHERE business_id=?1 AND id=?2",
                params![actor.business_id, role_id],
                |row| row.get::<_, i64>(0).map(|v| v == 1),
            ).optional()?;
            match system { None => return Err(AccessError::NotFound), Some(true) => return Err(AccessError::Unauthorized), Some(false) => {} }
            let before = role_permission_codes(tx, &actor.business_id, role_id)?;
            for code in &codes {
                let known: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM permission_catalog WHERE code=?1)",
                    [code],
                    |row| row.get(0),
                )?;
                if !known { return Err(AccessError::InvalidInput("unknown permission code")); }
            }
            tx.execute("DELETE FROM role_permission WHERE business_id=?1 AND role_id=?2",
                params![actor.business_id, role_id])?;
            for code in &codes {
                tx.execute(
                    "INSERT INTO role_permission(business_id,role_id,permission_code) VALUES (?1,?2,?3)",
                    params![actor.business_id, role_id, code],
                )?;
            }
            append_audit(tx, actor, audit_id, "role.permissions_changed", "role",
                Some(role_id), now, reason, Some(serde_json::json!(before)),
                Some(serde_json::json!(codes)))?;
            Ok(())
        })
    }

    pub fn assign_role(
        db: &mut Database,
        actor: &AccessActor,
        assignment_id: &str,
        audit_id: &str,
        target_user_id: &str,
        role_id: &str,
        scope_branch_id: Option<&str>,
        now: &str,
    ) -> Result<(), AccessError> {
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "role.assign")?;
            ensure_target_branch(tx, actor, "role.assign", scope_branch_id, owner)?;
            let target_active: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM app_user WHERE business_id=?1 AND id=?2 AND status='active')",
                params![actor.business_id, target_user_id],
                |row| row.get(0),
            )?;
            if !target_active { return Err(AccessError::NotFound); }
            let role_exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM role WHERE business_id=?1 AND id=?2)",
                params![actor.business_id, role_id],
                |row| row.get(0),
            )?;
            if !role_exists { return Err(AccessError::NotFound); }
            let duplicate: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_role WHERE business_id=?1 AND user_id=?2
                 AND role_id=?3 AND scope_branch_id IS ?4)",
                params![actor.business_id, target_user_id, role_id, scope_branch_id],
                |row| row.get(0),
            )?;
            if duplicate { return Err(AccessError::Conflict); }
            tx.execute(
                "INSERT INTO user_role(id,business_id,user_id,role_id,scope_branch_id,created_at)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![assignment_id, actor.business_id, target_user_id, role_id, scope_branch_id, now],
            )?;
            append_audit(tx, actor, audit_id, "role.assigned", "user_role",
                Some(assignment_id), now, None, None,
                Some(serde_json::json!({"user_id": target_user_id, "role_id": role_id, "branch_id": scope_branch_id})))?;
            Ok(())
        })
    }

    pub fn revoke_role(
        db: &mut Database,
        actor: &AccessActor,
        audit_id: &str,
        target_user_id: &str,
        role_id: &str,
        scope_branch_id: Option<&str>,
        now: &str,
        reason: Option<&str>,
    ) -> Result<(), AccessError> {
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "role.assign")?;
            ensure_target_branch(tx, actor, "role.assign", scope_branch_id, owner)?;
            let assignment_id: Option<String> = tx.query_row(
                "SELECT id FROM user_role WHERE business_id=?1 AND user_id=?2 AND role_id=?3
                 AND scope_branch_id IS ?4",
                params![actor.business_id, target_user_id, role_id, scope_branch_id],
                |row| row.get(0),
            ).optional()?;
            let Some(assignment_id) = assignment_id else { return Err(AccessError::NotFound); };
            // Recorded, so that every branch takes it away.
            tx.execute("INSERT INTO user_role_removal(id,business_id,user_id,removed_at) VALUES (?1,?2,?3,?4)",
                params![assignment_id, actor.business_id, target_user_id, now])?;
            append_audit(tx, actor, audit_id, "role.revoked", "user_role",
                Some(&assignment_id), now, reason, None,
                Some(serde_json::json!({"user_id": target_user_id, "role_id": role_id, "branch_id": scope_branch_id})))?;
            Ok(())
        })
    }

    pub fn rename_role(
        db: &mut Database,
        actor: &AccessActor,
        role_id: &str,
        audit_id: &str,
        name: &str,
        now: &str,
        reason: Option<&str>,
    ) -> Result<Role, AccessError> {
        if !required(name, 1, 80) {
            return Err(AccessError::InvalidInput("role name"));
        }
        db.transaction(|tx| {
            let owner = ensure_actor(tx, actor, "role.manage")?;
            if !owner && actor.branch_id.is_some() {
                return Err(AccessError::Unauthorized);
            }
            let before: Option<(String, i64)> = tx
                .query_row(
                    "SELECT name,is_system FROM role WHERE business_id=?1 AND id=?2",
                    params![actor.business_id, role_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((old_name, system)) = before else {
                return Err(AccessError::NotFound);
            };
            if system == 1 {
                return Err(AccessError::Unauthorized);
            }
            tx.execute(
                "UPDATE role SET name=?3 WHERE business_id=?1 AND id=?2",
                params![actor.business_id, role_id, normalized(name)],
            )?;
            let role = Role {
                id: role_id.to_owned(),
                name: normalized(name),
                is_system: false,
            };
            append_audit(
                tx,
                actor,
                audit_id,
                "role.renamed",
                "role",
                Some(role_id),
                now,
                reason,
                Some(serde_json::json!({"name": old_name})),
                Some(serde_json::json!({"name": role.name})),
            )?;
            Ok(role)
        })
    }

    pub fn list_permissions(
        db: &Database,
        actor: &AccessActor,
    ) -> Result<Vec<Permission>, AccessError> {
        if !Self::has_permission(db, actor, "role.view")? {
            return Err(AccessError::Unauthorized);
        }
        db.read(|connection| {
            let mut statement = connection.prepare(
                "SELECT code,label,description,sensitive FROM permission_catalog ORDER BY code",
            )?;
            let rows = statement.query_map([], |row| {
                Ok(Permission {
                    code: row.get(0)?,
                    label: row.get(1)?,
                    description: row.get(2)?,
                    sensitive: row.get::<_, i64>(3)? == 1,
                })
            })?;
            rows.collect()
        })
        .map_err(AccessError::from)
    }

    pub fn list_roles(db: &Database, actor: &AccessActor) -> Result<Vec<Role>, AccessError> {
        // Whoever gives employees their roles must see which there are.
        if !Self::has_permission(db, actor, "role.view")?
            && !Self::has_permission(db, actor, "role.assign")?
        {
            return Err(AccessError::Unauthorized);
        }
        db.read(|connection| {
            let mut statement = connection.prepare(
                "SELECT id,name,is_system FROM role WHERE business_id=?1 ORDER BY is_system DESC,name,id",
            )?;
            let rows = statement.query_map([&actor.business_id], |row| {
                Ok(Role { id: row.get(0)?, name: row.get(1)?, is_system: row.get::<_, i64>(2)? == 1 })
            })?;
            rows.collect()
        }).map_err(AccessError::from)
    }

    pub fn role_permissions(
        db: &Database,
        actor: &AccessActor,
        role_id: &str,
    ) -> Result<Vec<String>, AccessError> {
        if !Self::has_permission(db, actor, "role.view")? {
            return Err(AccessError::Unauthorized);
        }
        db.read(|connection| {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM role WHERE business_id=?1 AND id=?2)",
                params![actor.business_id, role_id],
                |row| row.get(0),
            )?;
            if !exists { return Err(rusqlite::Error::QueryReturnedNoRows); }
            let mut statement = connection.prepare(
                "SELECT permission_code FROM role_permission WHERE business_id=?1 AND role_id=?2 ORDER BY permission_code",
            )?;
            let rows = statement.query_map(params![actor.business_id, role_id], |row| row.get(0))?;
            rows.collect()
        }).map_err(AccessError::from)
    }

    pub fn has_permission(
        db: &Database,
        actor: &AccessActor,
        permission: &str,
    ) -> Result<bool, AccessError> {
        if !required(permission, 1, 120) {
            return Err(AccessError::InvalidInput("permission code"));
        }
        db.read(|connection| {
            if let Some(branch_id) = actor.branch_id.as_deref() {
                let branch_active: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1)",
                    params![actor.business_id, branch_id],
                    |row| row.get(0),
                )?;
                if !branch_active { return Ok(false); }
            }
            let owner: Option<Option<String>> = connection.query_row(
                "SELECT owner_user_id FROM business WHERE id=?1 AND status='active'",
                [&actor.business_id],
                |row| row.get(0),
            ).optional()?;
            let device_active: bool = connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM device d JOIN branch b
                      ON b.business_id=d.business_id AND b.id=d.branch_id
                    WHERE d.business_id=?1 AND d.id=?2 AND d.status='active' AND b.is_active=1
                )",
                params![actor.business_id, actor.device_id],
                |row| row.get(0),
            )?;
            if !device_active { return Ok(false); }
            if owner.as_ref().and_then(|v| v.as_deref()) == Some(actor.user_id.as_str()) {
                return Ok(true);
            }
            let active: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM business b JOIN app_user u ON u.business_id=b.id
                 WHERE b.id=?1 AND u.id=?2 AND b.status='active' AND u.status='active')",
                params![actor.business_id, actor.user_id],
                |row| row.get(0),
            )?;
            if !active { return Ok(false); }
            connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM user_role ur JOIN role_permission rp
                    ON rp.business_id=ur.business_id AND rp.role_id=ur.role_id
                    WHERE ur.business_id=?1 AND ur.user_id=?2
                    AND (ur.scope_branch_id IS NULL OR ur.scope_branch_id=?3)
                    AND rp.permission_code=?4
                )",
                params![actor.business_id, actor.user_id, actor.branch_id, permission],
                |row| row.get(0),
            )
        }).map_err(AccessError::from)
    }

    pub fn list_audit(
        db: &Database,
        actor: &AccessActor,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<AuditRecord>, AccessError> {
        if limit == 0 || limit > 500 {
            return Err(AccessError::InvalidInput("audit page size"));
        }
        if !Self::has_permission(db, actor, "audit.view")? {
            return Err(AccessError::Unauthorized);
        }
        db.read(|connection| {
            let owner: Option<Option<String>> = connection.query_row(
                "SELECT owner_user_id FROM business WHERE id=?1 AND status='active'",
                [&actor.business_id],
                |row| row.get(0),
            ).optional()?;
            let is_owner = owner.as_ref().and_then(|v| v.as_deref()) == Some(actor.user_id.as_str());
            let active: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM app_user WHERE business_id=?1 AND id=?2 AND status='active')",
                params![actor.business_id, actor.user_id],
                |row| row.get(0),
            )?;
            if !active { return Err(rusqlite::Error::QueryReturnedNoRows); }
            let mut statement = connection.prepare(
                "SELECT id,actor_user_id,action,entity_type,entity_id,occurred_at,reason,
                        before_json,after_json,lower(hex(hash))
                 FROM audit_log WHERE business_id=?1
                   AND (?2=1 OR branch_id=?3)
                 ORDER BY rowid DESC LIMIT ?4 OFFSET ?5",
            )?;
            let rows = statement.query_map(params![actor.business_id, is_owner, actor.branch_id, limit, offset], |row| {
                Ok(AuditRecord {
                    id: row.get(0)?, actor_user_id: row.get(1)?, action: row.get(2)?,
                    entity_type: row.get(3)?, entity_id: row.get(4)?, occurred_at: row.get(5)?,
                    reason: row.get(6)?, before_json: row.get(7)?, after_json: row.get(8)?,
                    hash_hex: row.get(9)?,
                })
            })?;
            rows.collect()
        }).map_err(AccessError::from)
    }
}

fn role_permission_codes(
    tx: &Transaction<'_>,
    business_id: &str,
    role_id: &str,
) -> Result<Vec<String>, AccessError> {
    let mut statement = tx.prepare(
        "SELECT permission_code FROM role_permission
         WHERE business_id=?1 AND role_id=?2 ORDER BY permission_code",
    )?;
    let rows = statement.query_map(params![business_id, role_id], |row| row.get(0))?;
    Ok(rows.collect::<Result<Vec<String>, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Database, AccessActor) {
        let mut db = Database::open_in_memory(&[7_u8; 32]).expect("encrypted test database");
        db.transaction(|tx| -> Result<(), AccessError> {
            tx.execute(
                "INSERT INTO business(id,name,currency,time_zone,locale,status,owner_user_id,created_at,updated_at)
                 VALUES ('biz','Wholesale Demo','TZS','Africa/Dar_es_Salaam','en-TZ','provisioning',NULL,'2026-12-29T08:00:00Z','2026-12-29T08:00:00Z')",
                [],
            )?;
            for (id, login, name) in [("owner", "owner", "Owner"), ("staff", "staff", "Staff")] {
                tx.execute(
                    "INSERT INTO app_user(id,business_id,login,display_name,password_hash,status,created_at,updated_at)
                     VALUES (?1,'biz',?2,?3,'test-only-hash','active','2026-12-29T08:00:00Z','2026-12-29T08:00:00Z')",
                    params![id, login, name],
                )?;
            }
            tx.execute(
                "INSERT INTO branch(id,business_id,code,name,created_at,updated_at)
                 VALUES ('branch-1','biz','MAIN','Main Branch','2026-12-29T08:00:00Z','2026-12-29T08:00:00Z')",
                [],
            )?;
            tx.execute(
                "INSERT INTO device(id,business_id,branch_id,kind,number_prefix,created_at,updated_at)
                 VALUES ('device-1','biz','branch-1','hub','HQ','2026-12-29T08:00:00Z','2026-12-29T08:00:00Z')",
                [],
            )?;
            tx.execute(
                "UPDATE business SET owner_user_id='owner',status='active',updated_at='2026-12-29T08:00:00Z' WHERE id='biz'",
                [],
            )?;
            Ok(())
        }).expect("seed tenant");
        let actor = AccessActor {
            business_id: "biz".into(),
            user_id: "owner".into(),
            branch_id: None,
            device_id: "device-1".into(),
        };
        (db, actor)
    }

    fn employee_input(linked_user_id: Option<&str>) -> EmployeeInput {
        EmployeeInput {
            employee_number: "EMP-001".into(),
            full_name: "Test Employee".into(),
            phone: Some("+255700000000".into()),
            email: Some("employee@example.test".into()),
            job_title: Some("Storekeeper".into()),
            home_branch_id: Some("branch-1".into()),
            linked_user_id: linked_user_id.map(str::to_owned),
        }
    }

    #[test]
    fn owner_can_create_update_and_deactivate_employee_with_atomic_audit() {
        let (mut db, owner) = setup();
        let created = AccessControl::create_employee(
            &mut db,
            &owner,
            "emp-1",
            "audit-1",
            &employee_input(Some("staff")),
            "2026-12-29T08:01:00Z",
        )
        .unwrap();
        assert_eq!(created.status, "active");
        assert_eq!(created.linked_user_id.as_deref(), Some("staff"));

        let updated = AccessControl::update_employee(
            &mut db,
            &owner,
            "emp-1",
            "audit-2",
            &EmployeeInput {
                full_name: "Updated Employee".into(),
                ..employee_input(Some("staff"))
            },
            "2026-12-29T08:02:00Z",
            Some("Corrected name"),
        )
        .unwrap();
        assert_eq!(updated.full_name, "Updated Employee");

        let inactive = AccessControl::set_employee_active(
            &mut db,
            &owner,
            "emp-1",
            "audit-3",
            false,
            "2026-12-29T08:03:00Z",
            Some("Employment ended"),
        )
        .unwrap();
        assert_eq!(inactive.status, "inactive");
        assert!(!AccessControl::has_permission(
            &db,
            &AccessActor {
                user_id: "staff".into(),
                ..owner.clone()
            },
            "employee.view"
        )
        .unwrap());

        let edited_while_inactive = AccessControl::update_employee(
            &mut db,
            &owner,
            "emp-1",
            "audit-inactive-edit",
            &EmployeeInput {
                full_name: "Updated While Inactive".into(),
                ..employee_input(Some("staff"))
            },
            "2026-12-29T08:03:30Z",
            Some("Corrected personnel record"),
        )
        .unwrap();
        assert_eq!(edited_while_inactive.status, "inactive");

        let active = AccessControl::set_employee_active(
            &mut db,
            &owner,
            "emp-1",
            "audit-4",
            true,
            "2026-12-29T08:04:00Z",
            Some("Rehired"),
        )
        .unwrap();
        assert_eq!(active.status, "active");
        let audit = AccessControl::list_audit(&db, &owner, 20, 0).unwrap();
        assert_eq!(audit.len(), 5);
        assert!(audit.iter().all(|entry| entry.hash_hex.len() == 64));
    }

    #[test]
    fn custom_role_permissions_are_enforced_and_branch_scoped() {
        let (mut db, owner) = setup();
        AccessControl::create_role(
            &mut db,
            &owner,
            "role-viewer",
            "audit-role",
            "Branch Viewer",
            "2026-12-29T08:01:00Z",
        )
        .unwrap();
        AccessControl::set_role_permissions(
            &mut db,
            &owner,
            "role-viewer",
            "audit-perms",
            &["employee.view".into()],
            "2026-12-29T08:02:00Z",
            None,
        )
        .unwrap();
        AccessControl::assign_role(
            &mut db,
            &owner,
            "assignment-1",
            "audit-assign",
            "staff",
            "role-viewer",
            Some("branch-1"),
            "2026-12-29T08:03:00Z",
        )
        .unwrap();
        let staff = AccessActor {
            business_id: "biz".into(),
            user_id: "staff".into(),
            branch_id: Some("branch-1".into()),
            device_id: "device-1".into(),
        };
        assert!(AccessControl::has_permission(&db, &staff, "employee.view").unwrap());
        assert!(!AccessControl::has_permission(&db, &staff, "employee.create").unwrap());
        let other_branch = AccessActor {
            branch_id: None,
            ..staff.clone()
        };
        assert!(!AccessControl::has_permission(&db, &other_branch, "employee.view").unwrap());
        assert_eq!(
            AccessControl::list_employees(&db, &staff, false)
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            AccessControl::create_employee(
                &mut db,
                &staff,
                "emp-denied",
                "audit-denied",
                &employee_input(None),
                "2026-12-29T08:04:00Z",
            )
            .unwrap_err(),
            AccessError::Unauthorized
        );
    }

    #[test]
    fn a_branch_manager_keeps_only_the_people_of_that_branch() {
        let (mut db, owner) = setup();
        let now = "2027-01-01T08:00:00Z";
        db.transaction(|tx| -> Result<(), AccessError> {
            tx.execute_batch(
                "INSERT INTO branch(id,business_id,code,name,created_at,updated_at) VALUES ('branch-2','biz','ARU','Arusha','2027','2027');
                 INSERT INTO app_user(id,business_id,login,display_name,password_hash,status,created_at,updated_at)
                   VALUES ('second','biz','second','Second manager','x','active','2027','2027');
                 INSERT INTO role(id,business_id,name,is_system,created_at) VALUES ('mgr','biz','Branch Manager',0,'2027');
                 INSERT INTO role_permission(business_id,role_id,permission_code)
                   SELECT 'biz','mgr',code FROM permission_catalog WHERE code LIKE 'employee.%' OR code='role.assign';
                 INSERT INTO user_role(id,business_id,user_id,role_id,scope_branch_id,created_at)
                   VALUES ('a1','biz','staff','mgr','branch-2','2027'),('a2','biz','second','mgr','branch-2','2027');",
            )?;
            Ok(())
        })
        .unwrap();
        let of = |number: &str, branch: Option<&str>, user: Option<&str>| EmployeeInput {
            employee_number: number.into(),
            home_branch_id: branch.map(Into::into),
            ..employee_input(user)
        };
        let mut hire = |actor: &AccessActor, id: &str, input: &EmployeeInput| {
            AccessControl::create_employee(&mut db, actor, id, &format!("audit-{id}"), input, now)
        };
        let manager = AccessActor {
            user_id: "staff".into(),
            branch_id: Some("branch-2".into()),
            ..owner.clone()
        };
        hire(&owner, "shop", &of("1", None, None)).unwrap();
        hire(&owner, "main", &of("2", Some("branch-1"), None)).unwrap();
        hire(&owner, "other", &of("3", Some("branch-2"), Some("second"))).unwrap();
        hire(&manager, "mine", &of("4", Some("branch-2"), None)).unwrap();
        for elsewhere in [None, Some("branch-1")] {
            assert_eq!(
                hire(&manager, "no", &of("5", elsewhere, None)).unwrap_err(),
                AccessError::Unauthorized
            );
        }
        let seen = |actor: &AccessActor| -> Vec<String> {
            let all = AccessControl::list_employees(&db, actor, true).unwrap();
            let mut ids: Vec<String> = all.into_iter().map(|e| e.id).collect();
            ids.sort();
            ids
        };
        assert_eq!(seen(&manager), ["mine", "other"]);
        assert_eq!(seen(&owner), ["main", "mine", "other", "shop"]);
        let mut stop = |id: &str| {
            let audit = format!("stop-{id}");
            AccessControl::set_employee_active(&mut db, &manager, id, &audit, false, now, None)
        };
        assert!(stop("mine").is_ok());
        // Not someone of the main shop, and not the other manager of her own branch.
        for other in ["shop", "main", "other"] {
            assert_eq!(stop(other).unwrap_err(), AccessError::Unauthorized);
        }
    }

    #[test]
    fn duplicate_employee_numbers_and_unknown_permissions_are_rejected() {
        let (mut db, owner) = setup();
        AccessControl::create_employee(
            &mut db,
            &owner,
            "emp-1",
            "audit-1",
            &employee_input(None),
            "2026-12-29T08:01:00Z",
        )
        .unwrap();
        assert_eq!(
            AccessControl::create_employee(
                &mut db,
                &owner,
                "emp-2",
                "audit-2",
                &employee_input(None),
                "2026-12-29T08:02:00Z",
            )
            .unwrap_err(),
            AccessError::Conflict
        );
        AccessControl::create_role(
            &mut db,
            &owner,
            "role-1",
            "audit-3",
            "Test",
            "2026-12-29T08:03:00Z",
        )
        .unwrap();
        assert_eq!(
            AccessControl::set_role_permissions(
                &mut db,
                &owner,
                "role-1",
                "audit-4",
                &["not.a.real.permission".into()],
                "2026-12-29T08:04:00Z",
                None,
            )
            .unwrap_err(),
            AccessError::InvalidInput("unknown permission code")
        );
    }

    #[test]
    fn audit_history_cannot_be_updated_or_deleted() {
        let (mut db, owner) = setup();
        AccessControl::create_employee(
            &mut db,
            &owner,
            "emp-1",
            "audit-1",
            &employee_input(None),
            "2026-12-29T08:01:00Z",
        )
        .unwrap();
        let result = db.transaction(|tx| -> Result<(), AccessError> {
            tx.execute(
                "UPDATE audit_log SET reason='tampered' WHERE id='audit-1'",
                [],
            )?;
            Ok(())
        });
        assert!(result.is_err());
    }
}
