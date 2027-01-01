//! Turns every committed change into one event for the sync queue.
//!
//! SQLite reports each row a transaction touches. Before the commit, the final
//! state of those rows is written to `outbox` in the same transaction, so a
//! change and its event exist together or not at all, whichever service made
//! it. Without a row in `sync_connection` nothing is recorded.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

/// Format of the event payload.
pub const PAYLOAD_VERSION: i64 = 1;
const BASELINE_ROWS: usize = 500;

/// Records every branch may see and that the central service arbitrates.
pub const SHARED_TABLES: [&str; 19] = [
    "business",
    "branch",
    "app_user",
    "role",
    "role_permission",
    "employee",
    "user_role",
    "user_role_removal",
    "unit",
    "category",
    "product",
    "product_unit",
    "price",
    "location",
    "customer",
    "supplier",
    "supplier_contact",
    "expense_category",
    "notice",
];

/// Facts written only by the computer of the branch they belong to.
pub const BRANCH_TABLES: [&str; 38] = [
    "stock_document",
    "stock_document_line",
    "stock_transfer",
    "stock_transfer_line",
    "stock_transfer_receipt",
    "stock_transfer_receipt_line",
    "sale",
    "sale_line",
    "sale_return",
    "sale_return_line",
    "payment",
    "payment_reversal",
    "customer_credit",
    "allocation",
    "customer_opening",
    "customer_opening_reversal",
    "opening_allocation",
    "purchase_order",
    "purchase_order_line",
    "goods_receipt",
    "goods_receipt_line",
    "goods_receipt_reversal",
    "supplier_invoice",
    "supplier_invoice_line",
    "supplier_invoice_reversal",
    "supplier_return",
    "supplier_return_line",
    "supplier_payment",
    "supplier_payment_reversal",
    "supplier_credit",
    "supplier_allocation",
    "money_account",
    "cash_shift",
    "cash_document",
    "cash_count",
    "cash_entry",
    "stock_movement",
    "audit_log",
];

/// Never leave this computer: settings, secrets, queues and rebuildable totals.
pub const LOCAL_TABLES: [&str; 18] = [
    "schema_migrations",
    "permission_catalog",
    "default_role_permission",
    "app_meta",
    "command_receipt",
    "outbox",
    "inbox",
    "sync_cursor",
    "sync_exception",
    "sync_connection",
    "owner_bootstrap",
    "user_auth",
    "stock_balance",
    "device",
    "licence_file",
    "recovery_key",
    "backup_setting",
    "backup_record",
];

/// Drafts are private to the screen that makes them. Once the parent is posted
/// or approved, its lines travel with it.
const DRAFTS: [(&str, &str, &str); 2] = [
    ("sale", "sale_line", "sale_id"),
    ("purchase_order", "purchase_order_line", "order_id"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub table: String,
    pub rowid: i64,
    pub deleted: bool,
}

/// The connected device, its branch and epoch.
struct Stream {
    business_id: String,
    device_id: String,
    branch_id: String,
    epoch: i64,
    active: bool,
}

fn stream(connection: &Connection) -> Result<Option<Stream>> {
    connection
        .query_row(
            "SELECT c.business_id,c.device_id,c.epoch,d.branch_id,c.status='active' FROM sync_connection c
             JOIN device d ON d.business_id=c.business_id AND d.id=c.device_id WHERE c.id=1",
            [],
            |row| {
                Ok(Stream {
                    business_id: row.get(0)?,
                    device_id: row.get(1)?,
                    epoch: row.get(2)?,
                    branch_id: row.get(3)?,
                    active: row.get(4)?,
                })
            },
        )
        .optional()
}

fn json_value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(v) => v.into(),
        ValueRef::Real(v) => v.into(),
        ValueRef::Text(v) => String::from_utf8_lossy(v).into_owned().into(),
        ValueRef::Blob(v) => json!({ "hex": hex::encode(v) }),
    }
}

/// Rows of a synced table as JSON objects. Password hashes are left out.
fn rows(
    connection: &Connection,
    table: &str,
    filter: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<Vec<Value>> {
    let mut statement = connection.prepare(&format!("SELECT * FROM {table} WHERE {filter}"))?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let mut found = statement.query(values)?;
    let mut rows = Vec::new();
    while let Some(row) = found.next()? {
        let mut object = Map::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            if name != "password_hash" {
                object.insert(name.clone(), json_value(row.get_ref(index)?));
            }
        }
        rows.push(json!({ "t": table, "r": object }));
    }
    Ok(rows)
}

/// One shared row in the form it travels in.
pub fn row_by_id(connection: &Connection, table: &str, rowid: i64) -> Result<Option<Value>> {
    if !SHARED_TABLES.contains(&table) {
        return Ok(None);
    }
    Ok(rows(connection, table, "rowid=?1", &[&rowid])?.pop())
}

fn is_synced(table: &str) -> bool {
    SHARED_TABLES.contains(&table) || BRANCH_TABLES.contains(&table)
}

fn append(
    connection: &Connection,
    stream: &Stream,
    event_type: &str,
    payload: &Value,
) -> Result<()> {
    let payload = payload.to_string();
    let seq: i64 = connection.query_row(
        "SELECT COALESCE(max(seq),0)+1 FROM outbox WHERE business_id=?1 AND stream_id=?2 AND epoch=?3",
        params![stream.business_id, stream.device_id, stream.epoch],
        |row| row.get(0),
    )?;
    connection.execute(
        "INSERT INTO outbox(event_id,business_id,stream_id,epoch,seq,event_type,schema_version,payload_json,payload_hash,created_at)
         VALUES (lower(hex(randomblob(16))),?1,?2,?3,?4,?5,?6,?7,?8,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![
            stream.business_id,
            stream.device_id,
            stream.epoch,
            seq,
            event_type,
            PAYLOAD_VERSION,
            payload,
            Sha256::digest(payload.as_bytes()).to_vec()
        ],
    )?;
    Ok(())
}

/// Remembers which version of an account the other computers have.
fn others_have(connection: &Connection, user: &Value) -> Result<()> {
    connection.execute(
        "UPDATE user_auth SET shared_version=max(shared_version,?3) WHERE business_id=?1 AND user_id=?2",
        params![user["business_id"].as_str(), user["id"].as_str(), user["version"].as_i64().unwrap_or(0)],
    )?;
    Ok(())
}

/// Queues one event holding everything a transaction changed.
pub(crate) fn capture(connection: &Connection, changes: &[Change]) -> Result<()> {
    if !changes.iter().any(|c| is_synced(&c.table)) {
        return Ok(());
    }
    let Some(stream) = stream(connection)? else {
        return Ok(());
    };
    if !stream.active {
        return Err(rusqlite::Error::InvalidParameterName(
            "this computer may not record anything now".to_owned(),
        ));
    }
    let mut seen = HashSet::new();
    let mut out: Vec<Value> = Vec::new();
    let mut permissions_changed = false;
    let mut action: Option<(String, Option<String>)> = None;
    for change in changes {
        if !is_synced(&change.table) || !seen.insert((change.table.as_str(), change.rowid)) {
            continue;
        }
        let table = change.table.as_str();
        // Permissions are deleted and added in sets, so the whole set is sent.
        if table == "role_permission" {
            permissions_changed = true;
            continue;
        }
        if table == "audit_log" && action.is_none() {
            action = connection
                .query_row(
                    "SELECT action,actor_user_id FROM audit_log WHERE rowid=?1",
                    [change.rowid],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
        }
        if DRAFTS.iter().any(|(_, lines, _)| *lines == table) {
            continue;
        }
        if let Some((parent, lines, key)) = DRAFTS.iter().find(|(parent, _, _)| *parent == table) {
            // Neither a draft nor a discarded sale is a business fact.
            let found = rows(
                connection,
                parent,
                "rowid=?1 AND status NOT IN ('draft','discarded')",
                &[&change.rowid],
            )?;
            for row in found {
                let id = row["r"]["id"].as_str().unwrap_or_default().to_owned();
                out.push(row);
                out.extend(rows(connection, lines, &format!("{key}=?1"), &[&id])?);
            }
            continue;
        }
        if table == "app_user" {
            // Only the password changed, which belongs to this computer.
            let known = "rowid=?1 AND version>(SELECT a.shared_version FROM user_auth a
                          WHERE a.business_id=app_user.business_id AND a.user_id=app_user.id)";
            out.extend(rows(connection, table, known, &[&change.rowid])?);
            continue;
        }
        out.extend(rows(connection, table, "rowid=?1", &[&change.rowid])?);
    }
    for entry in out.iter().filter(|entry| entry["t"] == "app_user") {
        others_have(connection, &entry["r"])?;
    }
    // One computer writes a branch's facts. The services refuse this with a
    // clearer message; this is the last line of defence.
    let foreign = |entry: &Value| {
        let table = entry["t"].as_str().unwrap_or_default();
        table != "audit_log"
            && BRANCH_TABLES.contains(&table)
            && entry["r"]["branch_id"]
                .as_str()
                .is_some_and(|branch| branch != stream.branch_id)
    };
    if let Some(entry) = out.iter().find(|entry| foreign(entry)) {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "{} belongs to another branch's computer",
            entry["t"]
        )));
    }
    if out.is_empty() && !permissions_changed {
        return Ok(());
    }
    let mut payload = json!({ "rows": out });
    if permissions_changed {
        payload["sets"] = json!({
            "role_permission": rows(connection, "role_permission", "business_id=?1", &[&stream.business_id])?
                .into_iter().map(|row| row["r"].clone()).collect::<Vec<_>>()
        });
    }
    let (event_type, actor) = action.unwrap_or_else(|| ("change".to_owned(), None));
    payload["actor"] = json!(actor);
    append(connection, &stream, &event_type, &payload)
}

/// Queues an instruction for the central service, such as inviting a computer.
pub fn command(connection: &Connection, name: &str, actor: &str, body: &Value) -> Result<()> {
    match stream(connection)? {
        Some(stream) => append(
            connection,
            &stream,
            name,
            &json!({ "command": body, "actor": actor, "rows": [] }),
        ),
        None => Err(rusqlite::Error::InvalidQuery),
    }
}

/// Queues everything recorded before this computer was connected.
pub fn baseline(connection: &Connection) -> Result<usize> {
    let Some(stream) = stream(connection)? else {
        return Ok(0);
    };
    let mut events = 0;
    for table in SHARED_TABLES.iter().chain(&BRANCH_TABLES) {
        let filter = match DRAFTS
            .iter()
            .find(|(parent, lines, _)| parent == table || lines == table)
        {
            Some((parent, _, _)) if parent == table => {
                "status NOT IN ('draft','discarded')".to_owned()
            }
            Some((parent, _, key)) => format!(
                "EXISTS(SELECT 1 FROM {parent} p WHERE p.id={key} AND p.status NOT IN ('draft','discarded'))"
            ),
            None => "1=1".to_owned(),
        };
        let mut after = 0_i64;
        loop {
            let chunk = rows(
                connection,
                table,
                &format!("rowid>?1 AND {filter} ORDER BY rowid LIMIT {BASELINE_ROWS}"),
                &[&after],
            )?;
            if chunk.is_empty() {
                break;
            }
            for entry in chunk.iter().filter(|_| *table == "app_user") {
                others_have(connection, &entry["r"])?;
            }
            after = connection.query_row(
                &format!(
                    "SELECT max(rowid) FROM (SELECT rowid FROM {table} WHERE rowid>?1 AND {filter} ORDER BY rowid LIMIT {BASELINE_ROWS})"
                ),
                [after],
                |row| row.get(0),
            )?;
            append(
                connection,
                &stream,
                "baseline",
                &json!({ "rows": chunk, "actor": null }),
            )?;
            events += 1;
        }
    }
    Ok(events)
}

/// Writes one received row, replacing the local copy. Only synced tables and
/// columns this version knows are accepted.
pub fn apply_row(connection: &Connection, table: &str, row: &Map<String, Value>) -> Result<()> {
    let refuse = |what: String| rusqlite::Error::InvalidParameterName(what);
    if !is_synced(table) {
        return Err(refuse(format!("table {table}")));
    }
    let mut columns: BTreeMap<String, i64> = BTreeMap::new();
    let mut statement = connection.prepare_cached("SELECT name,pk FROM pragma_table_info(?1)")?;
    let mut found = statement.query([table])?;
    while let Some(column) = found.next()? {
        columns.insert(column.get(0)?, column.get(1)?);
    }
    let mut names: Vec<&str> = Vec::with_capacity(row.len() + 1);
    let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(row.len() + 1);
    for (name, value) in row {
        if !columns.contains_key(name) {
            return Err(refuse(format!("{table}.{name}")));
        }
        names.push(name);
        values.push(match value {
            Value::Null => rusqlite::types::Value::Null,
            Value::Bool(v) => i64::from(*v).into(),
            Value::Number(v) => match v.as_i64() {
                Some(v) => v.into(),
                None => return Err(refuse(format!("{table}.{name}"))),
            },
            Value::String(v) => v.clone().into(),
            Value::Object(v) => match v.get("hex").and_then(Value::as_str).map(hex::decode) {
                Some(Ok(bytes)) => bytes.into(),
                _ => return Err(refuse(format!("{table}.{name}"))),
            },
            Value::Array(_) => return Err(refuse(format!("{table}.{name}"))),
        });
    }
    let keys: Vec<&str> = columns
        .iter()
        .filter(|(_, pk)| **pk > 0)
        .map(|(name, _)| name.as_str())
        .collect();
    let updates: Vec<String> = names
        .iter()
        .filter(|name| !keys.contains(name))
        .map(|name| format!("{name}=excluded.{name}"))
        .collect();
    if table == "app_user" {
        // A password never travels. This can match no password until one is set here.
        names.push("password_hash");
        values.push("!".to_owned().into());
    }
    let marks: Vec<String> = (1..=names.len()).map(|n| format!("?{n}")).collect();
    let action = if updates.is_empty() {
        "NOTHING".to_owned()
    } else {
        format!("UPDATE SET {}", updates.join(","))
    };
    connection.execute(
        &format!(
            "INSERT INTO {table}({}) VALUES ({}) ON CONFLICT({}) DO {action}",
            names.join(","),
            marks.join(","),
            keys.join(",")
        ),
        rusqlite::params_from_iter(values),
    )?;
    after_arrival(connection, table, row)
}

/// What the triggers do for records made here. They are off while records arrive.
fn after_arrival(connection: &Connection, table: &str, row: &Map<String, Value>) -> Result<()> {
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or_default();
    let (business, id) = (text("business_id"), text("id"));
    match table {
        "app_user" => {
            connection.execute(
                "INSERT OR IGNORE INTO user_auth(business_id,user_id) VALUES (?1,?2)",
                [business, id],
            )?;
            if text("status") != "active" {
                // Ends open sessions, so that coming back later revives none.
                connection.execute(
                    "UPDATE user_auth SET auth_epoch=auth_epoch+1 WHERE business_id=?1 AND user_id=?2",
                    [business, id],
                )?;
            }
            others_have(connection, &Value::Object(row.clone()))?;
        }
        "user_role_removal" => {
            connection.execute(
                "DELETE FROM user_role WHERE business_id=?1 AND id=?2",
                [business, id],
            )?;
        }
        // It may arrive after its removal, or again.
        "user_role" => {
            connection.execute(
                "DELETE FROM user_role WHERE business_id=?1 AND id=?2 AND EXISTS(
                   SELECT 1 FROM user_role_removal r WHERE r.business_id=?1 AND r.id=?2)",
                [business, id],
            )?;
        }
        _ => {}
    }
    Ok(())
}

/// Applies a payload made by [`capture`] or [`baseline`].
pub fn apply_payload(connection: &Connection, payload: &Value) -> Result<()> {
    for entry in payload["rows"].as_array().into_iter().flatten() {
        if let (Some(table), Some(row)) = (entry["t"].as_str(), entry["r"].as_object()) {
            apply_row(connection, table, row)?;
        }
    }
    if let Some(set) = payload["sets"]["role_permission"].as_array() {
        connection.execute("DELETE FROM role_permission", [])?;
        for row in set.iter().filter_map(Value::as_object) {
            apply_row(connection, "role_permission", row)?;
        }
    }
    Ok(())
}
