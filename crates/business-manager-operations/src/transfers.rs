//! Transfers: dispatch takes stock out of the source; receiving, a separate
//! event, puts what arrived into the destination. Shortfalls and damage are
//! recorded and never become stock.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts;
use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::stock::{LocationRef, Movement, UnitRef, location_ref, next_number, post, unit_ref};
use crate::{OpsError, Result};

const MAX_LINES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferLineInput {
    pub product_unit_id: String,
    pub quantity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferInput {
    pub from_location_id: String,
    pub to_location_id: String,
    pub reason: Option<String>,
    pub reference: Option<String>,
    pub lines: Vec<TransferLineInput>,
    /// Record dispatch and full receipt together.
    #[serde(default)]
    pub receive_now: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptLineInput {
    pub transfer_line_id: String,
    pub received: Option<String>,
    pub damaged: Option<String>,
    pub short: Option<String>,
    pub reason: Option<String>,
    /// Quantities are in the base unit instead of the dispatched unit.
    #[serde(default)]
    pub in_base_units: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptInput {
    pub transfer_id: String,
    pub note: Option<String>,
    pub lines: Vec<ReceiptLineInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferLine {
    pub id: String,
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub base_unit: String,
    pub entered_quantity: String,
    /// The remaining quantities are in the base unit.
    pub quantity: String,
    pub received: String,
    pub damaged: String,
    pub short: String,
    pub outstanding: String,
    /// Outstanding in the dispatched unit, when that is exact.
    pub outstanding_in_unit: Option<String>,
    pub discrepancy_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: String,
    pub number: String,
    pub status: String,
    pub from_location_name: String,
    pub to_location_name: String,
    pub reason: String,
    pub reference: String,
    pub business_date: String,
    pub created_by_name: String,
    pub cancel_reason: Option<String>,
    pub has_discrepancy: bool,
    pub lines: Vec<TransferLine>,
    pub can_receive: bool,
    pub can_cancel: bool,
}

struct Header {
    transfer: Transfer,
    from: LocationRef,
    to: LocationRef,
    received_any: bool,
}

struct Stored {
    line: TransferLine,
    product_id: String,
    qty_base: i64,
    accounted: i64,
    qty_scale: u32,
    factor_num: i64,
    factor_den: i64,
}

fn stored_lines(session: &Session<'_>, transfer_id: &str) -> Result<Vec<Stored>> {
    let mut statement = session.connection().prepare(
        "SELECT n.id,n.product_id,p.sku,p.name,n.unit_name,u.symbol,n.entered_qty,n.qty_base,p.qty_scale,
                n.factor_num,n.factor_den,
                COALESCE(sum(r.received_base),0),COALESCE(sum(r.damaged_base),0),COALESCE(sum(r.short_base),0),
                json_group_array(r.discrepancy_reason) FILTER (WHERE r.discrepancy_reason<>'')
         FROM stock_transfer_line n
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         LEFT JOIN stock_transfer_receipt_line r ON r.business_id=n.business_id AND r.transfer_line_id=n.id
         WHERE n.business_id=?1 AND n.transfer_id=?2
         GROUP BY n.id ORDER BY n.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, transfer_id])?;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let qty_base: i64 = row.get(7)?;
        let qty_scale: u32 = row.get(8)?;
        let (factor_num, factor_den): (i64, i64) = (row.get(9)?, row.get(10)?);
        let (received, damaged, short): (i64, i64, i64) =
            (row.get(11)?, row.get(12)?, row.get(13)?);
        let reasons: String = row.get(14)?;
        let outstanding = qty_base - received - damaged - short;
        let format = |value| amounts::format_scaled(value, qty_scale);
        lines.push(Stored {
            product_id: row.get(1)?,
            qty_base,
            accounted: received + damaged + short,
            qty_scale,
            factor_num,
            factor_den,
            line: TransferLine {
                id: row.get(0)?,
                sku: row.get(2)?,
                product_name: row.get(3)?,
                unit_name: row.get(4)?,
                base_unit: row.get(5)?,
                entered_quantity: row.get(6)?,
                quantity: format(qty_base),
                received: format(received),
                damaged: format(damaged),
                short: format(short),
                outstanding: format(outstanding),
                outstanding_in_unit: amounts::from_base(
                    outstanding,
                    factor_num,
                    factor_den,
                    qty_scale,
                ),
                discrepancy_reasons: serde_json::from_str(&reasons).unwrap_or_default(),
            },
        });
    }
    Ok(lines)
}

fn header(session: &Session<'_>, id: &str) -> Result<Header> {
    let row = session
        .connection()
        .query_row(
            "SELECT t.doc_number,t.status,t.from_location_id,t.to_location_id,t.reason,t.reference,
                    t.business_date,COALESCE(a.display_name,'Unknown'),t.cancel_reason,
                    EXISTS(SELECT 1 FROM stock_transfer_receipt r WHERE r.business_id=t.business_id AND r.transfer_id=t.id),
                    EXISTS(SELECT 1 FROM stock_transfer_receipt r JOIN stock_transfer_receipt_line x
                             ON x.business_id=r.business_id AND x.receipt_id=r.id
                           WHERE r.business_id=t.business_id AND r.transfer_id=t.id AND (x.damaged_base>0 OR x.short_base>0))
             FROM stock_transfer t
             LEFT JOIN app_user a ON a.business_id=t.business_id AND a.id=t.created_by
             WHERE t.business_id=?1 AND t.id=?2",
            params![session.business_id, id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?, row.get::<_, String>(7)?, row.get::<_, Option<String>>(8)?,
                    row.get::<_, bool>(9)?, row.get::<_, bool>(10)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("transfer"))?;
    let (
        number,
        status,
        from_id,
        to_id,
        reason,
        reference,
        business_date,
        created_by_name,
        cancel_reason,
        received_any,
        has_discrepancy,
    ) = row;
    let from = location_ref(session, &from_id)?;
    let to = location_ref(session, &to_id)?;
    let open = status == "in_transit";
    Ok(Header {
        transfer: Transfer {
            id: id.to_owned(),
            number,
            from_location_name: from.name.clone(),
            to_location_name: to.name.clone(),
            reason,
            reference,
            business_date,
            created_by_name,
            cancel_reason,
            has_discrepancy,
            lines: Vec::new(),
            can_receive: open && session.allows("stock.transfer", Scope::Branch(&to.branch_id)),
            can_cancel: open
                && !received_any
                && session.allows("stock.transfer", Scope::Branch(&from.branch_id)),
            status,
        },
        from,
        to,
        received_any,
    })
}

fn full(session: &Session<'_>, id: &str) -> Result<Transfer> {
    let mut transfer = header(session, id)?.transfer;
    transfer.lines = stored_lines(session, id)?
        .into_iter()
        .map(|s| s.line)
        .collect();
    Ok(transfer)
}

fn transfer_json(transfer: &Transfer) -> serde_json::Value {
    json!({
        "number": transfer.number, "status": transfer.status,
        "from": transfer.from_location_name, "to": transfer.to_location_name,
        "lines": transfer.lines.iter().map(|l| json!({
            "sku": l.sku, "dispatched": format!("{} {}", l.quantity, l.base_unit),
            "received": l.received, "damaged": l.damaged, "short": l.short,
        })).collect::<Vec<_>>(),
    })
}

struct Arrival {
    line_id: String,
    product_id: String,
    received: i64,
    damaged: i64,
    short: i64,
    reason: String,
}

fn record_receipt(
    session: &Session<'_>,
    transfer_id: &str,
    to: &LocationRef,
    note: &str,
    arrivals: &[Arrival],
) -> Result<()> {
    to.require_active()?;
    let receipt_id = new_id()?;
    session.connection().execute(
        "INSERT INTO stock_transfer_receipt(id,business_id,transfer_id,received_by,received_at,business_date,note)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![receipt_id, session.business_id, transfer_id, session.user_id, session.now, session.today, note],
    )?;
    for arrival in arrivals {
        let line_id = new_id()?;
        session.connection().execute(
            "INSERT INTO stock_transfer_receipt_line(id,business_id,receipt_id,transfer_line_id,
                 received_base,damaged_base,short_base,discrepancy_reason)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                line_id,
                session.business_id,
                receipt_id,
                arrival.line_id,
                arrival.received,
                arrival.damaged,
                arrival.short,
                arrival.reason
            ],
        )?;
        if arrival.received > 0 {
            post(
                session,
                &Movement {
                    location: to,
                    product_id: &arrival.product_id,
                    qty_base: arrival.received,
                    movement_type: "transfer_in",
                    source_type: "stock_transfer_receipt",
                    source_id: &receipt_id,
                    source_line_id: &line_id,
                    reverses_id: None,
                },
            )?;
        }
    }
    if stored_lines(session, transfer_id)?
        .iter()
        .all(|l| l.accounted == l.qty_base)
    {
        session.connection().execute(
            "UPDATE stock_transfer SET status='completed' WHERE business_id=?1 AND id=?2",
            params![session.business_id, transfer_id],
        )?;
    }
    Ok(())
}

pub fn dispatch_transfer(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &TransferInput,
) -> Result<Transfer> {
    context::write(db, actor, "Transfer stock", |session| {
        let from = location_ref(session, &input.from_location_id)?;
        let to = location_ref(session, &input.to_location_id)?;
        session.require("stock.transfer", Scope::Branch(&from.branch_id))?;
        if input.receive_now {
            session.require("stock.transfer", Scope::Branch(&to.branch_id))?;
        }
        if let Some(id) = session.replay(request_id, input)? {
            return full(session, &id);
        }
        if from.id == to.id {
            return Err(OpsError::invalid(
                "toLocationId",
                "Choose two different locations.",
            ));
        }
        if session.is_connected() && to.branch_id != from.branch_id {
            return Err(OpsError::conflict(
                "Transfers to a branch with its own computer are not available yet.",
            ));
        }
        from.require_active()?;
        to.require_active()?;
        if input.lines.is_empty() || input.lines.len() > MAX_LINES {
            return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
        }
        let reason = optional_text(
            input.reason.as_deref().unwrap_or_default(),
            "reason",
            "Reason",
            240,
        )?;
        let reference = optional_text(
            input.reference.as_deref().unwrap_or_default(),
            "reference",
            "Reference",
            80,
        )?;
        let mut lines: Vec<(UnitRef, String, i64)> = Vec::with_capacity(input.lines.len());
        for line in &input.lines {
            let unit = unit_ref(session, &line.product_unit_id)?;
            let base = amounts::to_base(
                &line.quantity,
                unit.factor_num,
                unit.factor_den,
                unit.qty_scale,
                "quantity",
            )?;
            if base == 0 {
                return Err(OpsError::invalid(
                    "quantity",
                    "Quantities must be above zero.",
                ));
            }
            lines.push((unit, line.quantity.trim().to_owned(), base));
        }
        let id = new_id()?;
        let number = next_number(session, "stock_transfer", "1=1", "TRF")?;
        session.connection().execute(
            "INSERT INTO stock_transfer(id,business_id,from_location_id,to_location_id,device_id,doc_number,
                 status,reason,reference,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,'in_transit',?7,?8,?9,?10,?11)",
            params![id, session.business_id, from.id, to.id, session.device_id, number, reason, reference,
                session.user_id, session.now, session.today],
        )?;
        let mut arrivals = Vec::new();
        for (index, (unit, entered, base)) in lines.iter().enumerate() {
            let line_id = new_id()?;
            session.connection().execute(
                "INSERT INTO stock_transfer_line(id,business_id,transfer_id,line_no,product_id,product_unit_id,
                     unit_name,factor_num,factor_den,entered_qty,qty_base)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![line_id, session.business_id, id, index as i64 + 1, unit.product_id,
                    unit.product_unit_id, unit.unit_name, unit.factor_num, unit.factor_den, entered, base],
            )?;
            post(
                session,
                &Movement {
                    location: &from,
                    product_id: &unit.product_id,
                    qty_base: -base,
                    movement_type: "transfer_out",
                    source_type: "stock_transfer",
                    source_id: &id,
                    source_line_id: &line_id,
                    reverses_id: None,
                },
            )?;
            arrivals.push(Arrival {
                line_id,
                product_id: unit.product_id.clone(),
                received: *base,
                damaged: 0,
                short: 0,
                reason: String::new(),
            });
        }
        let dispatched = full(session, &id)?;
        session.audit(
            "transfer.dispatched",
            "stock_transfer",
            Some(&id),
            Some(&from.branch_id),
            Some(&reason),
            None,
            Some(transfer_json(&dispatched)),
        )?;
        if input.receive_now {
            record_receipt(session, &id, &to, "Received with dispatch", &arrivals)?;
            let received = full(session, &id)?;
            session.audit(
                "transfer.received",
                "stock_transfer",
                Some(&id),
                Some(&to.branch_id),
                None,
                None,
                Some(transfer_json(&received)),
            )?;
        }
        session.remember(request_id, input, &id)?;
        full(session, &id)
    })
}

pub fn receive_transfer(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &ReceiptInput,
) -> Result<Transfer> {
    context::write(db, actor, "Receive transfer", |session| {
        let head = header(session, &input.transfer_id)?;
        session.require("stock.transfer", Scope::Branch(&head.to.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return full(session, &id);
        }
        if head.transfer.status != "in_transit" {
            return Err(OpsError::conflict("This transfer is already finished."));
        }
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            240,
        )?;
        let stored = stored_lines(session, &input.transfer_id)?;
        let mut arrivals: Vec<Arrival> = Vec::new();
        for line in &input.lines {
            let target = stored
                .iter()
                .find(|s| s.line.id == line.transfer_line_id)
                .ok_or(OpsError::NotFound("transfer line"))?;
            if arrivals.iter().any(|a| a.line_id == line.transfer_line_id) {
                return Err(OpsError::invalid("lines", "A line is listed twice."));
            }
            let (num, den) = if line.in_base_units {
                (1, 1)
            } else {
                (target.factor_num, target.factor_den)
            };
            let scale = target.qty_scale;
            // In base units a quantity is already what the product's precision describes.
            let parse = |value: &Option<String>, field| match value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                None => Ok(0),
                Some(value) => amounts::to_base(value, num, den, scale, field),
            };
            let received = parse(&line.received, "received")?;
            let damaged = parse(&line.damaged, "damaged")?;
            let short = parse(&line.short, "short")?;
            let total = received + damaged + short;
            if total == 0 {
                continue;
            }
            if total > target.qty_base - target.accounted {
                return Err(OpsError::invalid(
                    "received",
                    format!(
                        "{}: more than is still in transit.",
                        target.line.product_name
                    ),
                ));
            }
            let reason = optional_text(
                line.reason.as_deref().unwrap_or_default(),
                "reason",
                "Reason",
                240,
            )?;
            if (damaged > 0 || short > 0) && reason.is_empty() {
                return Err(OpsError::invalid(
                    "reason",
                    "Explain the damaged or missing quantity.",
                ));
            }
            arrivals.push(Arrival {
                line_id: line.transfer_line_id.clone(),
                product_id: target.product_id.clone(),
                received,
                damaged,
                short,
                reason,
            });
        }
        if arrivals.is_empty() {
            return Err(OpsError::invalid(
                "lines",
                "Enter at least one received, damaged or short quantity.",
            ));
        }
        record_receipt(session, &input.transfer_id, &head.to, &note, &arrivals)?;
        let after = full(session, &input.transfer_id)?;
        session.audit(
            "transfer.received",
            "stock_transfer",
            Some(&input.transfer_id),
            Some(&head.to.branch_id),
            Some(&note),
            None,
            Some(transfer_json(&after)),
        )?;
        session.remember(request_id, input, &input.transfer_id)?;
        Ok(after)
    })
}

/// Cancels a transfer nothing has arrived from, returning the stock to the source.
pub fn cancel_transfer(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<Transfer> {
    context::write(db, actor, "Cancel transfer", |session| {
        let head = header(session, id)?;
        session.require("stock.transfer", Scope::Branch(&head.from.branch_id))?;
        if head.transfer.status != "in_transit" {
            return Err(OpsError::conflict("This transfer is already finished."));
        }
        if head.received_any {
            return Err(OpsError::conflict(
                "Part of this transfer has arrived. Receive the rest, or record it as short.",
            ));
        }
        let reason = text(reason, "reason", "Reason", 240)?;
        let movements: Vec<(String, String, i64, String)> = {
            let mut statement = session.connection().prepare(
                "SELECT id,product_id,qty_base,source_line_id FROM stock_movement
                 WHERE business_id=?1 AND source_type='stock_transfer' AND source_id=?2
                   AND movement_type='transfer_out' ORDER BY rowid",
            )?;
            let rows = statement.query_map(params![session.business_id, id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (movement_id, product_id, qty_base, line_id) in movements {
            post(
                session,
                &Movement {
                    location: &head.from,
                    product_id: &product_id,
                    qty_base: -qty_base,
                    movement_type: "reversal",
                    source_type: "stock_transfer",
                    source_id: id,
                    source_line_id: &line_id,
                    reverses_id: Some(&movement_id),
                },
            )?;
        }
        session.connection().execute(
            "UPDATE stock_transfer SET status='cancelled',cancelled_by=?3,cancelled_at=?4,cancel_reason=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.user_id, session.now, reason],
        )?;
        let after = full(session, id)?;
        session.audit(
            "transfer.cancelled",
            "stock_transfer",
            Some(id),
            Some(&head.from.branch_id),
            Some(&reason),
            Some(json!({"status": "in_transit"})),
            Some(transfer_json(&after)),
        )?;
        Ok(after)
    })
}

/// Transfers touching a branch the caller may see, newest first.
pub fn list_transfers(db: &Database, actor: &Actor) -> Result<Vec<Transfer>> {
    const VIEW: [&str; 2] = ["stock.view", "stock.transfer"];
    context::read(db, actor, |session| {
        let (all, branches) = session.branches_with(&VIEW);
        if !all && branches == "[]" {
            return Err(OpsError::denied("stock.view"));
        }
        let ids: Vec<String> = {
            let mut statement = session.connection().prepare(
                "SELECT t.id FROM stock_transfer t
                 JOIN location f ON f.business_id=t.business_id AND f.id=t.from_location_id
                 JOIN location d ON d.business_id=t.business_id AND d.id=t.to_location_id
                 WHERE t.business_id=?1 AND (?2
                       OR f.branch_id IN (SELECT value FROM json_each(?3))
                       OR d.branch_id IN (SELECT value FROM json_each(?3)))
                 ORDER BY t.status='in_transit' DESC, t.rowid DESC LIMIT 100",
            )?;
            let rows = statement.query_map(params![session.business_id, all, branches], |row| {
                row.get(0)
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        ids.iter().map(|id| full(session, id)).collect()
    })
}
