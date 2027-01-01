//! The one audit writer and reader. Employee and role administration and every
//! operation in this crate append to the same hash-chained `audit_log`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::context::{self, Scope};
use crate::{OpsError, Result};
use bm_core::actor::Actor;
use business_manager_db::Database;

/// One event. Built only by Rust services; there is no command that writes audit rows.
pub struct Entry<'a> {
    pub id: &'a str,
    pub business_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub device_id: &'a str,
    pub actor_user_id: &'a str,
    pub action: &'a str,
    pub entity_type: &'a str,
    pub entity_id: Option<&'a str>,
    pub occurred_at: &'a str,
    pub reason: Option<&'a str>,
    pub before_json: Option<String>,
    pub after_json: Option<String>,
}

// Field order is part of the hash format used since Milestone 4. Do not reorder.
#[derive(Serialize)]
struct HashInput<'a> {
    business_id: &'a str,
    actor_user_id: &'a str,
    action: &'a str,
    entity_type: &'a str,
    entity_id: Option<&'a str>,
    occurred_at: &'a str,
    reason: Option<&'a str>,
    before_json: &'a Option<String>,
    after_json: &'a Option<String>,
}

fn chain_hash(previous: Option<&[u8]>, input: &HashInput<'_>) -> Vec<u8> {
    let payload = serde_json::to_vec(input).expect("audit strings always serialise");
    let mut hasher = Sha256::new();
    if let Some(previous) = previous {
        hasher.update(previous);
    }
    hasher.update(&payload);
    hasher.finalize().to_vec()
}

/// Appends inside the caller's transaction, so the event and the change it
/// describes commit or roll back together.
pub fn append(connection: &Connection, entry: &Entry<'_>) -> rusqlite::Result<()> {
    // The plus sign keeps SQLite on the newest rows instead of sorting them all.
    let previous: Option<Vec<u8>> = connection
        .query_row(
            "SELECT hash FROM audit_log WHERE +business_id=?1 ORDER BY rowid DESC LIMIT 1",
            [entry.business_id],
            |row| row.get(0),
        )
        .optional()?;
    let hash = chain_hash(
        previous.as_deref(),
        &HashInput {
            business_id: entry.business_id,
            actor_user_id: entry.actor_user_id,
            action: entry.action,
            entity_type: entry.entity_type,
            entity_id: entry.entity_id,
            occurred_at: entry.occurred_at,
            reason: entry.reason,
            before_json: &entry.before_json,
            after_json: &entry.after_json,
        },
    );
    connection.execute(
        "INSERT INTO audit_log
         (id,business_id,branch_id,device_id,actor_user_id,action,entity_type,entity_id,
          occurred_at,reason,before_json,after_json,prev_hash,hash)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![
            entry.id,
            entry.business_id,
            entry.branch_id,
            entry.device_id,
            entry.actor_user_id,
            entry.action,
            entry.entity_type,
            entry.entity_id,
            entry.occurred_at,
            entry.reason,
            entry.before_json,
            entry.after_json,
            previous,
            hash
        ],
    )?;
    Ok(())
}

/// Recomputes the chain. Returns the id of the first event that no longer matches.
pub fn verify_chain(
    connection: &Connection,
    business_id: &str,
) -> rusqlite::Result<Option<String>> {
    let mut statement = connection.prepare(
        "SELECT id,actor_user_id,action,entity_type,entity_id,occurred_at,reason,
                before_json,after_json,prev_hash,hash
         FROM audit_log WHERE business_id=?1 ORDER BY rowid",
    )?;
    let mut rows = statement.query([business_id])?;
    let mut previous: Option<Vec<u8>> = None;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let actor: Option<String> = row.get(1)?;
        let action: String = row.get(2)?;
        let entity_type: String = row.get(3)?;
        let entity_id: Option<String> = row.get(4)?;
        let occurred_at: String = row.get(5)?;
        let reason: Option<String> = row.get(6)?;
        let before_json: Option<String> = row.get(7)?;
        let after_json: Option<String> = row.get(8)?;
        let stored_previous: Option<Vec<u8>> = row.get(9)?;
        let stored: Vec<u8> = row.get(10)?;
        let expected = chain_hash(
            previous.as_deref(),
            &HashInput {
                business_id,
                actor_user_id: actor.as_deref().unwrap_or_default(),
                action: &action,
                entity_type: &entity_type,
                entity_id: entity_id.as_deref(),
                occurred_at: &occurred_at,
                reason: reason.as_deref(),
                before_json: &before_json,
                after_json: &after_json,
            },
        );
        if stored_previous != previous || stored != expected {
            return Ok(Some(id));
        }
        previous = Some(stored);
    }
    Ok(None)
}

/// Filter groups offered on screen, and the action prefixes each one covers.
const CATEGORIES: [(&str, &[&str]); 22] = [
    ("products", &["product.", "product_unit.", "unit."]),
    ("categories", &["category."]),
    ("prices", &["price."]),
    ("locations", &["location.", "branch."]),
    ("stock", &["stock."]),
    ("transfers", &["transfer."]),
    ("customers", &["customer."]),
    ("sales", &["sale."]),
    ("payments", &["payment."]),
    ("returns", &["return."]),
    ("suppliers", &["supplier."]),
    (
        "purchasing",
        &[
            "purchase.",
            "goods_receipt.",
            "supplier_invoice.",
            "supplier_payment.",
            "supplier_credit.",
            "supplier_return.",
        ],
    ),
    ("cash", &["cash."]),
    ("expenses", &["expense."]),
    ("reports", &["report."]),
    ("employees", &["employee."]),
    ("roles", &["role."]),
    ("settings", &["business.", "notice."]),
    ("sync", &["sync."]),
    ("licence", &["licence."]),
    ("backup", &["backup.", "recovery."]),
    ("denied", &["access."]),
];

fn category_of(action: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(_, prefixes)| prefixes.iter().any(|p| action.starts_with(p)))
        .map_or("other", |(name, _)| *name)
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuditFilter {
    pub search: Option<String>,
    pub category: Option<String>,
    pub actor_user_id: Option<String>,
    /// Local calendar dates (YYYY-MM-DD), inclusive.
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: String,
    pub occurred_at: String,
    pub local_time: String,
    pub action: String,
    pub category: &'static str,
    pub actor_user_id: Option<String>,
    pub actor_name: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub entity_label: String,
    pub branch_name: Option<String>,
    pub reason: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub hash_hex: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditPage {
    pub events: Vec<AuditEvent>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditActor {
    pub user_id: String,
    pub name: String,
}

const ENTITY_LABEL: &str = "
  CASE a.entity_type
    WHEN 'product' THEN (SELECT sku || ' · ' || name FROM product x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'category' THEN (SELECT name FROM category x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'unit' THEN (SELECT name FROM unit x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'product_unit' THEN (SELECT p.name || ' · ' || u.name FROM product_unit x
        JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
        JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
        WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'price' THEN (SELECT p.name || ' · ' || u.name FROM price y
        JOIN product_unit x ON x.business_id=y.business_id AND x.id=y.product_unit_id
        JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
        JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
        WHERE y.business_id=a.business_id AND y.id=a.entity_id)
    WHEN 'business' THEN (SELECT name FROM business x WHERE x.id=a.business_id)
    WHEN 'branch' THEN (SELECT name FROM branch x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'location' THEN (SELECT name FROM location x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'stock_document' THEN (SELECT doc_number FROM stock_document x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'stock_transfer' THEN (SELECT doc_number FROM stock_transfer x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'customer' THEN (SELECT name FROM customer x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'sale' THEN (SELECT COALESCE(doc_number,'Draft') FROM sale x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'payment' THEN (SELECT doc_number FROM payment x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'sale_return' THEN (SELECT doc_number FROM sale_return x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'supplier' THEN (SELECT name FROM supplier x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'purchase_order' THEN (SELECT doc_number FROM purchase_order x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'goods_receipt' THEN (SELECT doc_number FROM goods_receipt x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'supplier_invoice' THEN (SELECT doc_number FROM supplier_invoice x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'supplier_payment' THEN (SELECT doc_number FROM supplier_payment x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'supplier_credit' THEN (SELECT doc_number FROM supplier_credit x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'supplier_return' THEN (SELECT doc_number FROM supplier_return x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'money_account' THEN (SELECT name FROM money_account x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'cash_document' THEN (SELECT doc_number FROM cash_document x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'cash_count' THEN (SELECT doc_number FROM cash_count x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'expense_category' THEN (SELECT name FROM expense_category x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'cash_shift' THEN (SELECT m.name FROM cash_shift x JOIN money_account m ON m.business_id=x.business_id AND m.id=x.account_id
        WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'employee' THEN (SELECT full_name FROM employee x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'role' THEN (SELECT name FROM role x WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'user_role' THEN (SELECT u.display_name || ' · ' || r.name FROM app_user u, role r
        WHERE u.business_id=a.business_id AND r.business_id=a.business_id
          AND u.id=json_extract(a.after_json,'$.user_id') AND r.id=json_extract(a.after_json,'$.role_id'))
    WHEN 'notice' THEN (SELECT COALESCE(e.full_name,b.name,f.name) FROM notice x JOIN business f ON f.id=x.business_id
        LEFT JOIN employee e ON e.business_id=x.business_id AND e.id=x.employee_id
        LEFT JOIN branch b ON b.business_id=x.business_id AND b.id=x.branch_id
        WHERE x.business_id=a.business_id AND x.id=a.entity_id)
    WHEN 'permission' THEN (SELECT label FROM permission_catalog x WHERE x.code=a.entity_id)
  END";

fn like_pattern(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Searches persisted audit history. Branch-limited users see only their branches.
pub fn search(db: &Database, actor: &Actor, filter: &AuditFilter) -> Result<AuditPage> {
    let limit = filter.limit.unwrap_or(50);
    if limit == 0 || limit > 200 {
        return Err(OpsError::invalid(
            "limit",
            "Choose a page size from 1 to 200.",
        ));
    }
    let offset = filter.offset.unwrap_or(0);
    let prefixes: Option<String> = match filter.category.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(wanted) => {
            let (_, prefixes) = CATEGORIES
                .iter()
                .find(|(name, _)| *name == wanted)
                .ok_or_else(|| OpsError::invalid("category", "Unknown audit category."))?;
            Some(serde_json::to_string(prefixes).expect("static strings"))
        }
    };
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(like_pattern);
    let actor_filter = filter.actor_user_id.as_deref().filter(|s| !s.is_empty());

    context::read(db, actor, |session| {
        session.require("audit.view", Scope::Any)?;
        let date_from = filter.date_from.as_deref().filter(|d| !d.is_empty());
        let date_to = filter.date_to.as_deref().filter(|d| !d.is_empty());
        if let Some(date) = date_from {
            session.check_date("dateFrom", date)?;
        }
        if let Some(date) = date_to {
            session.check_date("dateTo", date)?;
        }
        let (all_branches, branches) = session.branches_with(&["audit.view"]);
        let sql = format!(
            "SELECT * FROM (
               SELECT a.id, a.occurred_at, strftime('%Y-%m-%d %H:%M', a.occurred_at, 'localtime') AS local_time,
                      a.action, a.actor_user_id, COALESCE(u.display_name,'Unknown') AS actor_name,
                      a.entity_type, a.entity_id, COALESCE(({ENTITY_LABEL}),'') AS entity_label,
                      b.name AS branch_name, a.reason, a.before_json, a.after_json,
                      lower(hex(a.hash)) AS hash_hex, a.rowid AS seq
               FROM audit_log a
               LEFT JOIN app_user u ON u.business_id=a.business_id AND u.id=a.actor_user_id
               LEFT JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
               WHERE a.business_id=?1
                 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3)))
                 AND (?4 IS NULL OR EXISTS (SELECT 1 FROM json_each(?4) p
                       WHERE substr(a.action,1,length(p.value))=p.value))
                 AND (?5 IS NULL OR a.actor_user_id=?5)
                 AND (?6 IS NULL OR date(a.occurred_at,'localtime')>=?6)
                 AND (?7 IS NULL OR date(a.occurred_at,'localtime')<=?7)
             )
             WHERE ?8 IS NULL
                OR action LIKE ?8 ESCAPE '\\' OR entity_label LIKE ?8 ESCAPE '\\'
                OR actor_name LIKE ?8 ESCAPE '\\' OR reason LIKE ?8 ESCAPE '\\'
             ORDER BY seq DESC LIMIT ?9 OFFSET ?10"
        );
        let mut statement = session.connection().prepare(&sql)?;
        let mut events = statement
            .query_map(
                params![
                    session.business_id,
                    all_branches,
                    branches,
                    prefixes,
                    actor_filter,
                    date_from,
                    date_to,
                    search,
                    i64::from(limit) + 1,
                    i64::from(offset)
                ],
                |row| {
                    let action: String = row.get(3)?;
                    let before: Option<String> = row.get(11)?;
                    let after: Option<String> = row.get(12)?;
                    Ok(AuditEvent {
                        id: row.get(0)?,
                        occurred_at: row.get(1)?,
                        local_time: row.get(2)?,
                        category: category_of(&action),
                        action,
                        actor_user_id: row.get(4)?,
                        actor_name: row.get(5)?,
                        entity_type: row.get(6)?,
                        entity_id: row.get(7)?,
                        entity_label: row.get(8)?,
                        branch_name: row.get(9)?,
                        reason: row.get(10)?,
                        before: before.and_then(|text| serde_json::from_str(&text).ok()),
                        after: after.and_then(|text| serde_json::from_str(&text).ok()),
                        hash_hex: row.get(13)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = events.len() > limit as usize;
        events.truncate(limit as usize);
        Ok(AuditPage { events, has_more })
    })
}

/// People who appear in the history the caller may see, for the employee filter.
pub fn actors(db: &Database, actor: &Actor) -> Result<Vec<AuditActor>> {
    context::read(db, actor, |session| {
        session.require("audit.view", Scope::Any)?;
        let (all_branches, branches) = session.branches_with(&["audit.view"]);
        let mut statement = session.connection().prepare(
            "SELECT DISTINCT u.id, u.display_name FROM audit_log a
             JOIN app_user u ON u.business_id=a.business_id AND u.id=a.actor_user_id
             WHERE a.business_id=?1 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3)))
             ORDER BY u.display_name, u.id",
        )?;
        let rows = statement.query_map(
            params![session.business_id, all_branches, branches],
            |row| {
                Ok(AuditActor {
                    user_id: row.get(0)?,
                    name: row.get(1)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}
