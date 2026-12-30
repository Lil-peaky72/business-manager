//! Authenticated Tauri commands for employee, role, permission and audit screens.
//! Actor identity is always resolved from the in-process Rust session; the webview
//! cannot choose a business, user, branch, or device identifier.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bm_core::actor::ActorProvider;
use business_manager_db::Database;
use serde::Deserialize;
use tauri::State;

use crate::access_control::{
    AccessActor, AccessControl, AccessError, AuditRecord, Employee, EmployeeInput, Permission, Role,
};
use crate::database::EncryptedDatabase;
use crate::identity::IdentityState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmployeePayload {
    pub employee_number: String,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub job_title: Option<String>,
    pub home_branch_id: Option<String>,
}

impl From<EmployeePayload> for EmployeeInput {
    fn from(value: EmployeePayload) -> Self {
        Self {
            employee_number: value.employee_number,
            full_name: value.full_name,
            phone: value.phone,
            email: value.email,
            job_title: value.job_title,
            home_branch_id: value.home_branch_id,
            // Only the staff service links an account to an employee.
            linked_user_id: None,
        }
    }
}

async fn run<T: Send + 'static>(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    operation: impl FnOnce(&mut Database, &AccessActor) -> Result<T, AccessError> + Send + 'static,
) -> Result<T, String> {
    let identity = identity.inner().clone();
    let database = database.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let authenticated = identity
            .require_actor()
            .map_err(|_| business_manager_operations::OpsError::NotAuthenticated.to_string())?;
        database
            .with_access(|db| {
                let actor = AccessActor::from_authenticated_actor(db, &authenticated)?;
                operation(db, &actor)
            })
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|_| "local operation failed".to_owned())?
}

fn new_id() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "could not create record identifier".to_owned())?;
    let mut output = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    Ok(output)
}

fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[tauri::command]
pub async fn list_employees(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    include_inactive: bool,
) -> Result<Vec<Employee>, String> {
    run(identity, database, move |db, actor| {
        AccessControl::list_employees(db, actor, include_inactive)
    })
    .await
}

#[tauri::command]
pub async fn create_employee(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    input: EmployeePayload,
) -> Result<Employee, String> {
    let id = new_id()?;
    let audit_id = new_id()?;
    let now = utc_now();
    run(identity, database, move |db, actor| {
        AccessControl::create_employee(db, actor, &id, &audit_id, &input.into(), &now)
    })
    .await
}

#[tauri::command]
pub async fn update_employee(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    employee_id: String,
    input: EmployeePayload,
    reason: Option<String>,
) -> Result<Employee, String> {
    let audit_id = new_id()?;
    let now = utc_now();
    run(identity, database, move |db, actor| {
        let mut input = EmployeeInput::from(input);
        input.linked_user_id = AccessControl::linked_user(db, actor, &employee_id)?;
        AccessControl::update_employee(
            db,
            actor,
            &employee_id,
            &audit_id,
            &input,
            &now,
            reason.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn set_employee_active(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    employee_id: String,
    active: bool,
    reason: Option<String>,
) -> Result<Employee, String> {
    let audit_id = new_id()?;
    let now = utc_now();
    run(identity, database, move |db, actor| {
        AccessControl::set_employee_active(
            db,
            actor,
            &employee_id,
            &audit_id,
            active,
            &now,
            reason.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn list_roles(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
) -> Result<Vec<Role>, String> {
    run(identity, database, |db, actor| {
        AccessControl::list_roles(db, actor)
    })
    .await
}

#[tauri::command]
pub async fn list_permissions(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
) -> Result<Vec<Permission>, String> {
    run(identity, database, |db, actor| {
        AccessControl::list_permissions(db, actor)
    })
    .await
}

#[tauri::command]
pub async fn role_permissions(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    role_id: String,
) -> Result<Vec<String>, String> {
    run(identity, database, move |db, actor| {
        AccessControl::role_permissions(db, actor, &role_id)
    })
    .await
}

#[tauri::command]
pub async fn create_role(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    name: String,
) -> Result<Role, String> {
    let id = new_id()?;
    let audit_id = new_id()?;
    let now = utc_now();
    run(identity, database, move |db, actor| {
        AccessControl::create_role(db, actor, &id, &audit_id, &name, &now)
    })
    .await
}

#[tauri::command]
pub async fn set_role_permissions(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    role_id: String,
    permissions: Vec<String>,
    reason: Option<String>,
) -> Result<(), String> {
    let audit_id = new_id()?;
    let now = utc_now();
    run(identity, database, move |db, actor| {
        AccessControl::set_role_permissions(
            db,
            actor,
            &role_id,
            &audit_id,
            &permissions,
            &now,
            reason.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn list_audit(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<AuditRecord>, String> {
    let limit = limit.unwrap_or(100);
    let offset = offset.unwrap_or(0);
    run(identity, database, move |db, actor| {
        AccessControl::list_audit(db, actor, limit, offset)
    })
    .await
}
