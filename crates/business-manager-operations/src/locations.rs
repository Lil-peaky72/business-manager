//! Branches (create and list only) and the stock locations inside them.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::{OpsError, Result};

const VIEW: [&str; 3] = ["warehouse.view", "warehouse.manage", "stock.view"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub id: String,
    pub code: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub id: String,
    pub branch_id: String,
    pub branch_name: String,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub notes: String,
    pub is_active: bool,
    pub version: i64,
    /// Products with a non-zero balance here.
    pub stocked_products: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocationInput {
    pub branch_id: String,
    pub kind: String,
    pub name: String,
    pub address: Option<String>,
    pub notes: Option<String>,
}

const LOCATION_COLUMNS: &str = "
  l.id,l.branch_id,b.name,l.kind,l.name,l.address,l.notes,l.is_active,l.version,
  (SELECT count(*) FROM stock_balance s WHERE s.business_id=l.business_id AND s.location_id=l.id AND s.on_hand_base<>0)
  FROM location l JOIN branch b ON b.business_id=l.business_id AND b.id=l.branch_id";

fn location_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Location> {
    Ok(Location {
        id: row.get(0)?,
        branch_id: row.get(1)?,
        branch_name: row.get(2)?,
        kind: row.get(3)?,
        name: row.get(4)?,
        address: row.get(5)?,
        notes: row.get(6)?,
        is_active: row.get(7)?,
        version: row.get(8)?,
        stocked_products: row.get(9)?,
    })
}

fn location(session: &Session<'_>, id: &str) -> Result<Location> {
    session
        .connection()
        .query_row(
            &format!("SELECT {LOCATION_COLUMNS} WHERE l.business_id=?1 AND l.id=?2"),
            params![session.business_id, id],
            location_row,
        )
        .optional()?
        .ok_or(OpsError::NotFound("location"))
}

fn viewable(session: &Session<'_>) -> Result<(bool, String)> {
    let scope = session.branches_with(&VIEW);
    if !scope.0 && scope.1 == "[]" {
        return Err(OpsError::denied("warehouse.view"));
    }
    Ok(scope)
}

pub fn list_branches(db: &Database, actor: &Actor) -> Result<Vec<Branch>> {
    context::read(db, actor, |session| {
        let (all, branches) = viewable(session)?;
        let mut statement = session.connection().prepare(
            "SELECT id,code,name,is_active FROM branch
             WHERE business_id=?1 AND (?2 OR id IN (SELECT value FROM json_each(?3)))
             ORDER BY CASE WHEN code='MAIN' THEN 0 ELSE 1 END, lower(name)",
        )?;
        let rows = statement.query_map(params![session.business_id, all, branches], |row| {
            Ok(Branch {
                id: row.get(0)?,
                code: row.get(1)?,
                name: row.get(2)?,
                is_active: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn create_branch(db: &mut Database, actor: &Actor, code: &str, name: &str) -> Result<Branch> {
    context::write(db, actor, "Create branch", |session| {
        add_branch(session, code, name)
    })
}

/// Creates a branch as part of a larger change.
pub fn add_branch(session: &Session<'_>, code: &str, name: &str) -> Result<Branch> {
    session.require("branch.create", Scope::Business)?;
    let code = text(code, "code", "Branch code", 12)?.to_ascii_uppercase();
    if !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(OpsError::invalid(
            "code",
            "Branch code can use letters, digits and hyphens.",
        ));
    }
    let name = text(name, "name", "Branch name", 160)?;
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND (code=?2 OR lower(name)=lower(?3)))",
        params![session.business_id, code, name],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict(
            "A branch with this code or name already exists.",
        ));
    }
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO branch(id,business_id,code,name,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5)",
        params![id, session.business_id, code, name, session.now],
    )?;
    session.audit(
        "branch.created",
        "branch",
        Some(&id),
        Some(&id),
        None,
        None,
        Some(json!({"code": code, "name": name})),
    )?;
    Ok(Branch {
        id,
        code,
        name,
        is_active: true,
    })
}

/// The first place for goods of a new branch, so that its manager can start at once.
pub fn add_first_location(session: &Session<'_>, branch_id: &str, name: &str) -> Result<()> {
    session.require("warehouse.manage", Scope::Business)?;
    let any: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM location WHERE business_id=?1 AND branch_id=?2)",
        params![session.business_id, branch_id],
        |row| row.get(0),
    )?;
    if any {
        return Ok(());
    }
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO location(id,business_id,branch_id,kind,name,created_at,updated_at)
         VALUES (?1,?2,?3,'shopfloor',?4,?5,?5)",
        params![id, session.business_id, branch_id, name, session.now],
    )?;
    session.audit(
        "location.created",
        "location",
        Some(&id),
        Some(branch_id),
        None,
        None,
        Some(json!({"name": name})),
    )
}

pub fn list_locations(db: &Database, actor: &Actor) -> Result<Vec<Location>> {
    context::read(db, actor, |session| {
        let (all, branches) = viewable(session)?;
        let mut statement = session.connection().prepare(&format!(
            "SELECT {LOCATION_COLUMNS}
             WHERE l.business_id=?1 AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))
             ORDER BY l.is_active DESC, lower(b.name), lower(l.name)"
        ))?;
        let rows =
            statement.query_map(params![session.business_id, all, branches], location_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

struct Clean {
    name: String,
    address: String,
    notes: String,
}

fn check_input(
    session: &Session<'_>,
    input: &LocationInput,
    except: Option<&str>,
) -> Result<Clean> {
    if !matches!(input.kind.as_str(), "warehouse" | "shopfloor") {
        return Err(OpsError::invalid("kind", "Choose warehouse or shop floor."));
    }
    let clean = Clean {
        name: text(&input.name, "name", "Location name", 80)?,
        address: optional_text(
            input.address.as_deref().unwrap_or_default(),
            "address",
            "Address",
            240,
        )?,
        notes: optional_text(
            input.notes.as_deref().unwrap_or_default(),
            "notes",
            "Notes",
            500,
        )?,
    };
    let active: Option<bool> = session
        .connection()
        .query_row(
            "SELECT is_active FROM branch WHERE business_id=?1 AND id=?2",
            params![session.business_id, input.branch_id],
            |row| row.get(0),
        )
        .optional()?;
    if active != Some(true) {
        return Err(OpsError::NotFound("branch"));
    }
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM location WHERE business_id=?1 AND branch_id=?2
         AND lower(name)=lower(?3) AND id IS NOT ?4)",
        params![session.business_id, input.branch_id, clean.name, except],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict(
            "This branch already has a location with that name.",
        ));
    }
    Ok(clean)
}

fn location_json(l: &Location) -> serde_json::Value {
    json!({
        "name": l.name, "type": l.kind, "branch": l.branch_name,
        "address": l.address, "notes": l.notes, "active": l.is_active,
    })
}

pub fn create_location(
    db: &mut Database,
    actor: &Actor,
    input: &LocationInput,
) -> Result<Location> {
    context::write(db, actor, "Create location", |session| {
        session.require("warehouse.manage", Scope::Branch(&input.branch_id))?;
        let clean = check_input(session, input, None)?;
        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO location(id,business_id,branch_id,kind,name,address,notes,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8)",
            params![id, session.business_id, input.branch_id, input.kind, clean.name,
                clean.address, clean.notes, session.now],
        )?;
        let created = location(session, &id)?;
        session.audit(
            "location.created",
            "location",
            Some(&id),
            Some(&input.branch_id),
            None,
            None,
            Some(location_json(&created)),
        )?;
        Ok(created)
    })
}

pub fn update_location(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    input: &LocationInput,
) -> Result<Location> {
    context::write(db, actor, "Edit location", |session| {
        let before = location(session, id)?;
        session.require("warehouse.manage", Scope::Branch(&before.branch_id))?;
        session.require("warehouse.manage", Scope::Branch(&input.branch_id))?;
        if before.version != version {
            return Err(OpsError::conflict(
                "This record changed since you opened it. Reload and try again.",
            ));
        }
        let clean = check_input(session, input, Some(id))?;
        if before.branch_id != input.branch_id {
            let used: bool = session.connection().query_row(
                "SELECT EXISTS(SELECT 1 FROM stock_document WHERE business_id=?1 AND location_id=?2)
                     OR EXISTS(SELECT 1 FROM stock_movement WHERE business_id=?1 AND location_id=?2)
                     OR EXISTS(SELECT 1 FROM stock_transfer WHERE business_id=?1
                               AND (from_location_id=?2 OR to_location_id=?2))",
                params![session.business_id, id],
                |row| row.get(0),
            )?;
            if used {
                return Err(OpsError::conflict(
                    "A location with stock history cannot move to another branch.",
                ));
            }
        }
        session.connection().execute(
            "UPDATE location SET branch_id=?3,kind=?4,name=?5,address=?6,notes=?7,version=version+1,updated_at=?8
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, input.branch_id, input.kind, clean.name,
                clean.address, clean.notes, session.now],
        )?;
        let after = location(session, id)?;
        session.audit(
            "location.updated",
            "location",
            Some(id),
            Some(&after.branch_id),
            None,
            Some(location_json(&before)),
            Some(location_json(&after)),
        )?;
        Ok(after)
    })
}

pub fn set_location_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<Location> {
    let operation = if active {
        "Activate location"
    } else {
        "Deactivate location"
    };
    context::write(db, actor, operation, |session| {
        let before = location(session, id)?;
        session.require("warehouse.manage", Scope::Branch(&before.branch_id))?;
        if before.version != version {
            return Err(OpsError::conflict(
                "This record changed since you opened it. Reload and try again.",
            ));
        }
        if before.is_active == active {
            return Ok(before);
        }
        if !active {
            let busy: Option<&str> = session.connection().query_row(
                "SELECT CASE
                   WHEN EXISTS(SELECT 1 FROM stock_balance WHERE business_id=?1 AND location_id=?2 AND on_hand_base<>0)
                     THEN 'stock'
                   WHEN EXISTS(SELECT 1 FROM stock_document WHERE business_id=?1 AND location_id=?2 AND status='pending')
                     THEN 'pending'
                   WHEN EXISTS(SELECT 1 FROM stock_transfer WHERE business_id=?1 AND status='in_transit'
                               AND (from_location_id=?2 OR to_location_id=?2))
                     THEN 'transit'
                 END",
                params![session.business_id, id],
                |row| {
                    Ok(row.get::<_, Option<String>>(0)?.and_then(|reason| match reason.as_str() {
                        "stock" => Some("Move or clear its stock before deactivating this location."),
                        "pending" => Some("Approve or reject its pending stock requests first."),
                        "transit" => Some("Finish or cancel its transfers in transit first."),
                        _ => None,
                    }))
                },
            )?;
            if let Some(message) = busy {
                return Err(OpsError::conflict(message));
            }
        }
        session.connection().execute(
            "UPDATE location SET is_active=?3,version=version+1,updated_at=?4 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, active, session.now],
        )?;
        let action = if active {
            "location.activated"
        } else {
            "location.deactivated"
        };
        session.audit(
            action,
            "location",
            Some(id),
            Some(&before.branch_id),
            None,
            Some(json!({"active": before.is_active})),
            Some(json!({"active": active})),
        )?;
        location(session, id)
    })
}
