//! Purchase orders and the deliveries made against them.
//!
//! An order creates neither stock nor debt. A delivery puts what was accepted
//! into stock through the ledger, in the same transaction; damaged goods are
//! recorded but never become stock. What is owed comes from the supplier's
//! invoice (see [`crate::payables`]).

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, format_money, format_scaled, parse_money};
use crate::context::{
    self, Scope, Session, check_version, new_id, optional_text, search_term, text,
};
use crate::stock::{self, UnitRef, location_ref, next_number, unit_ref};
use crate::suppliers::active_supplier;
use crate::{OpsError, Result};

const MAX_LINES: usize = 200;

/// Anyone who prices or approves purchases, or was given `cost.view`, sees costs.
pub(crate) fn sees_cost(session: &Session<'_>, branch_id: &str) -> bool {
    [
        "cost.view",
        "purchase.create",
        "purchase.approve",
        "supplier_invoice.record",
    ]
    .iter()
    .any(|code| session.allows(code, Scope::Branch(branch_id)))
}

// Orders -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrderLineInput {
    pub product_unit_id: String,
    pub quantity: String,
    /// Expected cost of one of that unit.
    pub unit_cost: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrderInput {
    pub supplier_id: String,
    /// Where the goods should arrive.
    pub location_id: String,
    pub expected_date: Option<String>,
    pub note: Option<String>,
    pub lines: Vec<OrderLineInput>,
}

/// A record and the version it was opened at.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordRef {
    pub id: String,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderLine {
    pub id: String,
    pub product_id: String,
    pub product_unit_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub quantity: String,
    pub base_unit: String,
    /// In the base unit.
    pub ordered: String,
    pub received: String,
    pub damaged: String,
    /// Not delivered yet; `0` once everything arrived.
    pub remaining: String,
    /// The same in the ordered unit, when that is exact.
    pub remaining_in_unit: Option<String>,
    pub unit_cost: Option<String>,
    pub total: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub id: String,
    pub number: String,
    /// `draft`, `approved`, `closed` or `cancelled`.
    pub status: String,
    /// `none`, `partial` or `full`.
    pub received_state: String,
    pub version: i64,
    pub supplier_id: String,
    pub supplier_name: String,
    pub branch_id: String,
    pub branch_name: String,
    pub location_id: String,
    pub location_name: String,
    pub expected_date: Option<String>,
    pub note: String,
    pub currency: String,
    pub total: Option<String>,
    pub business_date: String,
    pub created_by_name: String,
    pub approved_by_name: Option<String>,
    pub ended_by_name: Option<String>,
    pub end_reason: Option<String>,
    pub lines: Vec<OrderLine>,
    pub can_edit: bool,
    pub can_approve: bool,
    pub can_receive: bool,
    pub can_close: bool,
    pub can_cancel: bool,
}

struct OrderRow {
    order: Order,
    created_by: String,
}

const ORDER_SELECT: &str = "
  SELECT o.id,o.doc_number,o.status,o.version,o.supplier_id,s.name,o.branch_id,b.name,o.location_id,l.name,
         o.expected_date,o.note,o.currency,o.total_minor,o.business_date,
         COALESCE(c.display_name,'Unknown'),a.display_name,e.display_name,o.end_reason,o.created_by,
         (SELECT CASE WHEN max(got)=0 THEN 'none' WHEN min(got>=ordered)=1 THEN 'full' ELSE 'partial' END FROM (
            SELECT n.qty_base AS ordered,COALESCE((SELECT sum(t.qty_base+t.damaged_base) FROM goods_receipt_line_state t
                     WHERE t.business_id=n.business_id AND t.order_line_id=n.id),0) AS got
            FROM purchase_order_line n WHERE n.business_id=o.business_id AND n.order_id=o.id))
  FROM purchase_order o
  JOIN supplier s ON s.business_id=o.business_id AND s.id=o.supplier_id
  JOIN branch b ON b.business_id=o.business_id AND b.id=o.branch_id
  JOIN location l ON l.business_id=o.business_id AND l.id=o.location_id
  LEFT JOIN app_user c ON c.business_id=o.business_id AND c.id=o.created_by
  LEFT JOIN app_user a ON a.business_id=o.business_id AND a.id=o.approved_by
  LEFT JOIN app_user e ON e.business_id=o.business_id AND e.id=o.ended_by
  WHERE o.business_id=?1";

fn order_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<OrderRow> {
    let branch_id: String = row.get(6)?;
    let status: String = row.get(2)?;
    let received_state: String = row.get(20)?;
    let created_by: String = row.get(19)?;
    let currency: String = row.get(12)?;
    let allows = |code| session.allows(code, Scope::Branch(&branch_id));
    let (draft, approved) = (status == "draft", status == "approved");
    let approver = allows("purchase.approve");
    let own = created_by == session.user_id;
    let total = sees_cost(session, &branch_id)
        .then(|| format_money(row.get(13)?, &currency))
        .transpose()?;
    Ok(OrderRow {
        order: Order {
            id: row.get(0)?,
            number: row.get(1)?,
            version: row.get(3)?,
            supplier_id: row.get(4)?,
            supplier_name: row.get(5)?,
            branch_name: row.get(7)?,
            location_id: row.get(8)?,
            location_name: row.get(9)?,
            expected_date: row.get(10)?,
            note: row.get(11)?,
            total,
            business_date: row.get(14)?,
            created_by_name: row.get(15)?,
            approved_by_name: row.get(16)?,
            ended_by_name: row.get(17)?,
            end_reason: row.get(18)?,
            lines: Vec::new(),
            can_edit: draft && allows("purchase.create"),
            can_approve: draft && approver && (session.in_charge || !own),
            can_receive: approved && allows("goods_receipt.post"),
            can_close: approved && received_state != "none" && approver,
            can_cancel: (draft && (approver || own))
                || (approved && received_state == "none" && approver),
            currency,
            branch_id,
            received_state,
            status,
        },
        created_by,
    })
}

fn load_order(session: &Session<'_>, id: &str) -> Result<OrderRow> {
    let mut statement = session
        .connection()
        .prepare(&format!("{ORDER_SELECT} AND o.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let mut found = match rows.next()? {
        Some(row) => order_row(session, row)?,
        None => return Err(OpsError::NotFound("purchase order")),
    };
    let show_cost = found.order.total.is_some();
    let mut statement = session.connection().prepare(
        "SELECT n.id,n.product_id,n.product_unit_id,p.sku,p.name,n.unit_name,n.entered_qty,u.symbol,p.qty_scale,
                n.factor_num,n.factor_den,n.qty_base,n.unit_cost_minor,n.line_total_minor,
                COALESCE((SELECT sum(t.qty_base) FROM goods_receipt_line_state t
                   WHERE t.business_id=n.business_id AND t.order_line_id=n.id),0),
                COALESCE((SELECT sum(t.damaged_base) FROM goods_receipt_line_state t
                   WHERE t.business_id=n.business_id AND t.order_line_id=n.id),0)
         FROM purchase_order_line n
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE n.business_id=?1 AND n.order_id=?2 ORDER BY n.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let scale: u32 = row.get(8)?;
        let (ordered, received, damaged): (i64, i64, i64) =
            (row.get(11)?, row.get(14)?, row.get(15)?);
        let remaining = (ordered - received - damaged).max(0);
        let money = |minor: i64| format_money(minor, &found.order.currency);
        found.order.lines.push(OrderLine {
            id: row.get(0)?,
            product_id: row.get(1)?,
            product_unit_id: row.get(2)?,
            sku: row.get(3)?,
            product_name: row.get(4)?,
            unit_name: row.get(5)?,
            quantity: row.get(6)?,
            base_unit: row.get(7)?,
            ordered: format_scaled(ordered, scale),
            received: format_scaled(received, scale),
            damaged: format_scaled(damaged, scale),
            remaining: format_scaled(remaining, scale),
            remaining_in_unit: amounts::from_base(remaining, row.get(9)?, row.get(10)?, scale),
            unit_cost: show_cost.then(|| money(row.get(12)?)).transpose()?,
            total: show_cost.then(|| money(row.get(13)?)).transpose()?,
        });
    }
    Ok(found)
}

fn order_json(order: &Order) -> serde_json::Value {
    json!({
        "number": order.number, "status": order.status, "supplier": order.supplier_name,
        "location": order.location_name, "total": order.total, "expected": order.expected_date,
        "lines": order.lines.iter().map(|l| json!({
            "sku": l.sku, "quantity": format!("{} {}", l.quantity, l.unit_name), "cost": l.unit_cost,
        })).collect::<Vec<_>>(),
    })
}

/// A unit that may be bought, of a product still in use.
fn buying_unit(session: &Session<'_>, product_unit_id: &str) -> Result<UnitRef> {
    let unit = unit_ref(session, product_unit_id)?;
    if !unit.product_active {
        return Err(OpsError::conflict(format!(
            "{} is inactive.",
            unit.product_name
        )));
    }
    if !unit.for_purchase {
        return Err(OpsError::invalid(
            "productUnitId",
            format!("{} is not bought in {}.", unit.product_name, unit.unit_name),
        ));
    }
    Ok(unit)
}

/// Creates a draft order, or replaces the content of one.
pub fn save_order(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    draft: Option<&RecordRef>,
    input: &OrderInput,
) -> Result<Order> {
    context::write(db, actor, "Prepare purchase order", |session| {
        let location = location_ref(session, &input.location_id)?;
        session.require("purchase.create", Scope::Branch(&location.branch_id))?;
        let payload = json!({"draft": draft, "input": input});
        if let Some(id) = session.replay(request_id, &payload)? {
            return Ok(load_order(session, &id)?.order);
        }
        location.require_active()?;
        active_supplier(session, &input.supplier_id)?;
        let before = match draft {
            Some(draft) => {
                let row = load_order(session, &draft.id)?;
                session.require("purchase.create", Scope::Branch(&row.order.branch_id))?;
                if row.order.status != "draft" {
                    return Err(OpsError::conflict("This order is no longer a draft."));
                }
                check_version(draft.version, row.order.version)?;
                Some(row.order)
            }
            None => None,
        };
        let expected = input
            .expected_date
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if let Some(date) = expected {
            session.check_date("expectedDate", date)?;
        }
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            500,
        )?;
        if input.lines.is_empty() || input.lines.len() > MAX_LINES {
            return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
        }
        let mut lines: Vec<(UnitRef, String, i64, i64, i64)> =
            Vec::with_capacity(input.lines.len());
        for line in &input.lines {
            let unit = buying_unit(session, &line.product_unit_id)?;
            if lines
                .iter()
                .any(|l| l.0.product_unit_id == unit.product_unit_id)
            {
                return Err(OpsError::invalid(
                    "lines",
                    format!(
                        "{} is listed twice in {}.",
                        unit.product_name, unit.unit_name
                    ),
                ));
            }
            let quantity = amounts::to_base(
                &line.quantity,
                unit.factor_num,
                unit.factor_den,
                unit.qty_scale,
                "quantity",
            )?;
            if quantity == 0 {
                return Err(OpsError::invalid(
                    "quantity",
                    "Quantities must be above zero.",
                ));
            }
            let cost = parse_money(&line.unit_cost, &session.currency, "unitCost")?;
            let total = amounts::line_amount(
                cost,
                quantity,
                unit.factor_num,
                unit.factor_den,
                unit.qty_scale,
            )?;
            lines.push((unit, line.quantity.trim().to_owned(), quantity, cost, total));
        }
        let total = amounts::sum(lines.iter().map(|l| l.4))?;
        let id = match &before {
            Some(before) => {
                session.connection().execute(
                    "UPDATE purchase_order SET branch_id=?3,location_id=?4,supplier_id=?5,expected_date=?6,note=?7,total_minor=?8,
                         version=version+1,updated_at=?9 WHERE business_id=?1 AND id=?2",
                    params![session.business_id, before.id, location.branch_id, location.id, input.supplier_id,
                        expected, note, total, session.now],
                )?;
                session.connection().execute(
                    "DELETE FROM purchase_order_line WHERE business_id=?1 AND order_id=?2",
                    params![session.business_id, before.id],
                )?;
                before.id.clone()
            }
            None => {
                let id = new_id()?;
                session.connection().execute(
                    "INSERT INTO purchase_order(id,business_id,branch_id,location_id,device_id,supplier_id,doc_number,
                         expected_date,note,currency,total_minor,created_by,created_at,updated_at,business_date)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13,?14)",
                    params![id, session.business_id, location.branch_id, location.id, session.device_id, input.supplier_id,
                        next_number(session, "purchase_order", "1=1", "ORD")?, expected, note, session.currency, total,
                        session.user_id, session.now, session.today],
                )?;
                id
            }
        };
        for (index, (unit, entered, quantity, cost, line_total)) in lines.iter().enumerate() {
            session.connection().execute(
                "INSERT INTO purchase_order_line(id,business_id,order_id,line_no,product_id,product_unit_id,unit_name,
                     factor_num,factor_den,entered_qty,qty_base,unit_cost_minor,line_total_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![new_id()?, session.business_id, id, index as i64 + 1, unit.product_id, unit.product_unit_id,
                    unit.unit_name, unit.factor_num, unit.factor_den, entered, quantity, cost, line_total],
            )?;
        }
        let after = load_order(session, &id)?.order;
        session.audit(
            if before.is_some() {
                "purchase.draft_updated"
            } else {
                "purchase.draft_created"
            },
            "purchase_order",
            Some(&id),
            Some(&after.branch_id),
            None,
            before.as_ref().map(order_json),
            Some(order_json(&after)),
        )?;
        session.remember(request_id, &payload, &id)?;
        Ok(after)
    })
}

/// Allows the order to be sent and received. Nobody but the owner approves their own.
pub fn approve_order(db: &mut Database, actor: &Actor, order: &RecordRef) -> Result<Order> {
    context::write(db, actor, "Approve purchase order", |session| {
        let found = load_order(session, &order.id)?;
        let before = found.order;
        session.require("purchase.approve", Scope::Branch(&before.branch_id))?;
        if before.status != "draft" {
            return Err(OpsError::conflict("This order is no longer a draft."));
        }
        check_version(order.version, before.version)?;
        if found.created_by == session.user_id && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "purchase.approve".to_owned(),
                message: "You cannot approve your own purchase order.".to_owned(),
            });
        }
        active_supplier(session, &before.supplier_id)?;
        location_ref(session, &before.location_id)?.require_active()?;
        session.connection().execute(
            "UPDATE purchase_order SET status='approved',approved_by=?3,approved_at=?4,version=version+1,updated_at=?4
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, order.id, session.user_id, session.now],
        )?;
        let after = load_order(session, &order.id)?.order;
        session.audit(
            "purchase.approved",
            "purchase_order",
            Some(&order.id),
            Some(&after.branch_id),
            None,
            Some(json!({"status": "draft"})),
            Some(order_json(&after)),
        )?;
        Ok(after)
    })
}

/// Ends an order: cancelled if nothing arrived, otherwise closed short.
pub fn end_order(
    db: &mut Database,
    actor: &Actor,
    order: &RecordRef,
    reason: &str,
) -> Result<Order> {
    context::write(db, actor, "End purchase order", |session| {
        let found = load_order(session, &order.id)?;
        let before = found.order;
        // Whoever prepared a draft may withdraw it.
        if !(before.status == "draft" && found.created_by == session.user_id) {
            session.require("purchase.approve", Scope::Branch(&before.branch_id))?;
        }
        if before.status != "draft" && before.status != "approved" {
            return Err(OpsError::conflict("This order has already ended."));
        }
        check_version(order.version, before.version)?;
        let reason = text(reason, "reason", "Reason", 240)?;
        let status = if before.received_state == "none" {
            "cancelled"
        } else {
            "closed"
        };
        session.connection().execute(
            "UPDATE purchase_order SET status=?3,ended_by=?4,ended_at=?5,end_reason=?6,version=version+1,updated_at=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, order.id, status, session.user_id, session.now, reason],
        )?;
        let after = load_order(session, &order.id)?.order;
        session.audit(
            if status == "closed" {
                "purchase.closed"
            } else {
                "purchase.cancelled"
            },
            "purchase_order",
            Some(&order.id),
            Some(&after.branch_id),
            Some(&reason),
            Some(json!({"status": before.status})),
            Some(json!({"status": status, "number": after.number})),
        )?;
        Ok(after)
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PurchaseFilter {
    /// Number, supplier or the supplier's own reference.
    pub search: Option<String>,
    pub supplier_id: Option<String>,
    pub branch_id: Option<String>,
    /// Orders only: a status, or `open` for approved orders still awaiting goods.
    pub status: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub has_more: bool,
}

/// Values shared by every purchasing list: the clause expects them as ?1 to ?10.
pub(crate) const LIST_FILTER: &str = "
   AND (?2 OR {t}.branch_id IN (SELECT value FROM json_each(?3)))
   AND (?4 IS NULL OR instr(lower({t}.doc_number),?4)>0 OR instr(lower(s.name),?4)>0 OR instr(lower({ref}),?4)>0)
   AND (?5 IS NULL OR {t}.supplier_id=?5) AND (?6 IS NULL OR {t}.branch_id=?6)
   AND (?7 IS NULL OR {t}.business_date>=?7) AND (?8 IS NULL OR {t}.business_date<=?8)
   {extra}
   ORDER BY {t}.created_at DESC,{t}.rowid DESC LIMIT ?9 OFFSET ?10";

/// Runs one of the purchasing lists for the branches the user may see.
pub(crate) fn page<T>(
    session: &Session<'_>,
    filter: &PurchaseFilter,
    select: &str,
    (alias, reference, extra): (&str, &str, &str),
    mut map: impl FnMut(&rusqlite::Row<'_>) -> Result<T>,
) -> Result<Page<T>> {
    session.require("supplier.view", Scope::Any)?;
    let limit = filter.limit.unwrap_or(50).clamp(1, 200);
    let (from, to) =
        session.optional_period(filter.date_from.as_deref(), filter.date_to.as_deref())?;
    let (all, branches) = session.branches_with(&["supplier.view"]);
    let clause = LIST_FILTER
        .replace("{t}", alias)
        .replace("{ref}", reference)
        .replace("{extra}", extra);
    let mut statement = session.connection().prepare(&format!("{select}{clause}"))?;
    let mut rows = statement.query(params![
        session.business_id,
        all,
        branches,
        search_term(filter.search.as_deref()),
        filter.supplier_id.as_deref().filter(|v| !v.is_empty()),
        filter.branch_id.as_deref().filter(|v| !v.is_empty()),
        from,
        to,
        i64::from(limit) + 1,
        i64::from(filter.offset.unwrap_or(0))
    ])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        items.push(map(row)?);
    }
    let has_more = items.len() > limit as usize;
    items.truncate(limit as usize);
    Ok(Page { items, has_more })
}

/// Orders without their lines, newest first.
pub fn list_orders(db: &Database, actor: &Actor, filter: &PurchaseFilter) -> Result<Page<Order>> {
    let extra = match filter.status.as_deref().filter(|s| !s.is_empty()) {
        None => "",
        Some("open" | "approved") => "AND o.status='approved'",
        Some("draft") => "AND o.status='draft'",
        Some("closed") => "AND o.status='closed'",
        Some("cancelled") => "AND o.status='cancelled'",
        Some(_) => return Err(OpsError::invalid("status", "Unknown order status.")),
    };
    context::read(db, actor, |session| {
        page(
            session,
            filter,
            ORDER_SELECT,
            ("o", "o.note", extra),
            |row| Ok(order_row(session, row)?.order),
        )
    })
}

pub fn get_order(db: &Database, actor: &Actor, id: &str) -> Result<Order> {
    context::read(db, actor, |session| {
        let order = load_order(session, id)?.order;
        session.require("supplier.view", Scope::Branch(&order.branch_id))?;
        Ok(order)
    })
}

// Deliveries ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptLineInput {
    /// The order line being delivered; its unit and cost are used.
    pub order_line_id: Option<String>,
    /// For a delivery without an order.
    pub product_unit_id: Option<String>,
    /// Accepted into stock. May be zero when everything arrived damaged.
    pub quantity: String,
    /// Delivered but unusable.
    pub damaged: Option<String>,
    /// Without an order, or when it differs from the ordered cost.
    pub unit_cost: Option<String>,
    /// Needed when more than ordered arrives, or anything is damaged.
    pub difference_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptInput {
    pub order_id: Option<String>,
    /// Without an order.
    pub supplier_id: Option<String>,
    /// Without an order, or to receive at another location of the same branch.
    pub location_id: Option<String>,
    /// The number on the supplier's own delivery paper.
    pub supplier_reference: Option<String>,
    pub note: Option<String>,
    pub lines: Vec<ReceiptLineInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptLine {
    pub id: String,
    pub order_line_id: Option<String>,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub quantity: String,
    pub base_unit: String,
    /// In the base unit, like everything below it.
    pub accepted: String,
    pub damaged: String,
    pub invoiced: String,
    pub returned: String,
    /// Delivered, not invoiced and not sent back.
    pub to_invoice: String,
    /// Still possible to send back.
    pub returnable: String,
    pub unit_cost: Option<String>,
    pub difference_note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub id: String,
    pub number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub order_id: Option<String>,
    pub order_number: Option<String>,
    pub branch_id: String,
    pub branch_name: String,
    pub location_id: String,
    pub location_name: String,
    pub supplier_reference: String,
    pub note: String,
    pub business_date: String,
    pub created_by_name: String,
    pub is_reversed: bool,
    pub reversal_reason: Option<String>,
    pub reversed_by_name: Option<String>,
    pub lines: Vec<ReceiptLine>,
    pub can_reverse: bool,
    pub can_return: bool,
}

const RECEIPT_SELECT: &str = "
  SELECT r.id,r.doc_number,r.supplier_id,s.name,r.order_id,o.doc_number,r.branch_id,b.name,r.location_id,l.name,
         r.supplier_reference,r.note,r.business_date,COALESCE(c.display_name,'Unknown'),
         v.id IS NOT NULL,v.reason,w.display_name,
         EXISTS(SELECT 1 FROM goods_receipt_line_state t WHERE t.business_id=r.business_id AND t.receipt_id=r.id
                AND (t.invoiced_base>0 OR t.returned_base>0)),
         EXISTS(SELECT 1 FROM goods_receipt_line_state t WHERE t.business_id=r.business_id AND t.receipt_id=r.id
                AND t.qty_base>t.returned_base)
  FROM goods_receipt r
  JOIN supplier s ON s.business_id=r.business_id AND s.id=r.supplier_id
  JOIN branch b ON b.business_id=r.business_id AND b.id=r.branch_id
  JOIN location l ON l.business_id=r.business_id AND l.id=r.location_id
  LEFT JOIN purchase_order o ON o.business_id=r.business_id AND o.id=r.order_id
  LEFT JOIN app_user c ON c.business_id=r.business_id AND c.id=r.created_by
  LEFT JOIN goods_receipt_reversal v ON v.business_id=r.business_id AND v.receipt_id=r.id
  LEFT JOIN app_user w ON w.business_id=v.business_id AND w.id=v.created_by
  WHERE r.business_id=?1";

fn receipt_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<Receipt> {
    let branch_id: String = row.get(6)?;
    let is_reversed: bool = row.get(14)?;
    let (used, returnable): (bool, bool) = (row.get(17)?, row.get(18)?);
    let allows = |code| session.allows(code, Scope::Branch(&branch_id));
    Ok(Receipt {
        id: row.get(0)?,
        number: row.get(1)?,
        supplier_id: row.get(2)?,
        supplier_name: row.get(3)?,
        order_id: row.get(4)?,
        order_number: row.get(5)?,
        branch_name: row.get(7)?,
        location_id: row.get(8)?,
        location_name: row.get(9)?,
        supplier_reference: row.get(10)?,
        note: row.get(11)?,
        business_date: row.get(12)?,
        created_by_name: row.get(13)?,
        reversal_reason: row.get(15)?,
        reversed_by_name: row.get(16)?,
        lines: Vec::new(),
        can_reverse: !is_reversed && !used && allows("goods_receipt.reverse"),
        can_return: !is_reversed && returnable && allows("supplier_return.create"),
        is_reversed,
        branch_id,
    })
}

pub(crate) fn load_receipt(session: &Session<'_>, id: &str) -> Result<Receipt> {
    let mut statement = session
        .connection()
        .prepare(&format!("{RECEIPT_SELECT} AND r.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let mut receipt = match rows.next()? {
        Some(row) => receipt_row(session, row)?,
        None => return Err(OpsError::NotFound("delivery")),
    };
    let show_cost = sees_cost(session, &receipt.branch_id);
    let mut statement = session.connection().prepare(
        "SELECT n.id,n.order_line_id,n.product_id,p.sku,p.name,n.unit_name,n.entered_qty,u.symbol,p.qty_scale,
                n.qty_base,n.damaged_base,COALESCE(t.invoiced_base,0),COALESCE(t.returned_base,0),
                COALESCE(t.returned_uninvoiced_base,0),n.unit_cost_minor,n.difference_note,t.receipt_line_id IS NOT NULL
         FROM goods_receipt_line n
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         LEFT JOIN goods_receipt_line_state t ON t.business_id=n.business_id AND t.receipt_line_id=n.id
         WHERE n.business_id=?1 AND n.receipt_id=?2 ORDER BY n.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let scale: u32 = row.get(8)?;
        let (accepted, damaged, invoiced, returned, uninvoiced): (i64, i64, i64, i64, i64) = (
            row.get(9)?,
            row.get(10)?,
            row.get(11)?,
            row.get(12)?,
            row.get(13)?,
        );
        let live = i64::from(row.get::<_, bool>(16)?);
        let cost: Option<i64> = row.get(14)?;
        receipt.lines.push(ReceiptLine {
            id: row.get(0)?,
            order_line_id: row.get(1)?,
            product_id: row.get(2)?,
            sku: row.get(3)?,
            product_name: row.get(4)?,
            unit_name: row.get(5)?,
            quantity: row.get(6)?,
            base_unit: row.get(7)?,
            accepted: format_scaled(accepted, scale),
            damaged: format_scaled(damaged, scale),
            invoiced: format_scaled(invoiced, scale),
            returned: format_scaled(returned, scale),
            to_invoice: format_scaled(live * (accepted + damaged - invoiced - uninvoiced), scale),
            returnable: format_scaled(live * (accepted - returned), scale),
            unit_cost: cost
                .filter(|_| show_cost)
                .map(|c| format_money(c, &session.currency))
                .transpose()?,
            difference_note: row.get(15)?,
        });
    }
    Ok(receipt)
}

fn receipt_json(receipt: &Receipt) -> serde_json::Value {
    json!({
        "number": receipt.number, "supplier": receipt.supplier_name, "order": receipt.order_number,
        "location": receipt.location_name, "supplierReference": receipt.supplier_reference,
        "lines": receipt.lines.iter().map(|l| json!({
            "sku": l.sku, "accepted": format!("{} {}", l.accepted, l.base_unit), "damaged": l.damaged,
            "difference": l.difference_note,
        })).collect::<Vec<_>>(),
    })
}

struct Delivered {
    unit: UnitRef,
    order_line_id: Option<String>,
    entered: String,
    accepted: i64,
    damaged: i64,
    cost: Option<i64>,
    note: String,
}

/// The unit, product and cost fixed by an order line, plus what is still to come.
fn ordered_line(
    session: &Session<'_>,
    order_id: &str,
    line_id: &str,
) -> Result<(UnitRef, i64, i64)> {
    session
        .connection()
        .query_row(
            "SELECT p.id,p.sku,p.name,p.qty_scale,p.is_active,n.product_unit_id,n.unit_name,n.factor_num,n.factor_den,
                    n.unit_cost_minor,n.qty_base-COALESCE((SELECT sum(t.qty_base+t.damaged_base) FROM goods_receipt_line_state t
                       WHERE t.business_id=n.business_id AND t.order_line_id=n.id),0)
             FROM purchase_order_line n JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
             WHERE n.business_id=?1 AND n.order_id=?2 AND n.id=?3",
            params![session.business_id, order_id, line_id],
            |row| {
                Ok((
                    UnitRef {
                        product_id: row.get(0)?,
                        sku: row.get(1)?,
                        product_name: row.get(2)?,
                        qty_scale: row.get(3)?,
                        product_active: row.get(4)?,
                        product_unit_id: row.get(5)?,
                        unit_name: row.get(6)?,
                        factor_num: row.get(7)?,
                        factor_den: row.get(8)?,
                        for_sale: false,
                        for_purchase: true,
                    },
                    row.get(9)?,
                    row.get(10)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("order line"))
}

fn delivered_lines(
    session: &Session<'_>,
    input: &ReceiptInput,
    branch_id: &str,
) -> Result<Vec<Delivered>> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
    }
    let mut lines: Vec<Delivered> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let order_line = line.order_line_id.as_deref().filter(|v| !v.is_empty());
        let (unit, ordered_cost, remaining) = match (input.order_id.as_deref(), order_line) {
            (Some(order), Some(line)) => {
                let (unit, cost, remaining) = ordered_line(session, order, line)?;
                (unit, Some(cost), Some(remaining))
            }
            (None, Some(_)) => return Err(OpsError::NotFound("order line")),
            (_, None) => {
                let id = line.product_unit_id.as_deref().unwrap_or_default();
                (buying_unit(session, id)?, None, None)
            }
        };
        if order_line.is_some()
            && lines
                .iter()
                .any(|l| l.order_line_id.as_deref() == order_line)
        {
            return Err(OpsError::invalid(
                "lines",
                format!("{} is listed twice.", unit.product_name),
            ));
        }
        let convert = |value: &str, field| {
            amounts::to_base(
                value,
                unit.factor_num,
                unit.factor_den,
                unit.qty_scale,
                field,
            )
        };
        let accepted = convert(&line.quantity, "quantity")?;
        let damaged = match line
            .damaged
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(value) => convert(value, "damaged")?,
            None => 0,
        };
        if accepted + damaged == 0 {
            return Err(OpsError::invalid(
                "quantity",
                format!("Enter how much of {} arrived.", unit.product_name),
            ));
        }
        let note = optional_text(
            line.difference_note.as_deref().unwrap_or_default(),
            "differenceNote",
            "Explanation",
            240,
        )?;
        let over = remaining.is_some_and(|left| accepted + damaged > left.max(0));
        if (over || damaged > 0) && note.is_empty() {
            return Err(OpsError::invalid(
                "differenceNote",
                if over {
                    format!(
                        "More {} arrived than was ordered. Explain why it was accepted.",
                        unit.product_name
                    )
                } else {
                    format!("Describe the damage to {}.", unit.product_name)
                },
            ));
        }
        let cost = match line
            .unit_cost
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(value) => {
                if !sees_cost(session, branch_id) {
                    return Err(OpsError::denied("cost.view"));
                }
                Some(parse_money(value, &session.currency, "unitCost")?)
            }
            None => ordered_cost,
        };
        lines.push(Delivered {
            order_line_id: order_line.map(str::to_owned),
            entered: line.quantity.trim().to_owned(),
            unit,
            accepted,
            damaged,
            cost,
            note,
        });
    }
    Ok(lines)
}

/// Records a delivery and puts what was accepted into stock, or does neither.
pub fn receive_goods(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &ReceiptInput,
) -> Result<Receipt> {
    context::write(db, actor, "Receive goods", |session| {
        let order_id = input.order_id.as_deref().filter(|v| !v.is_empty());
        let order = order_id
            .map(|id| load_order(session, id))
            .transpose()?
            .map(|o| o.order);
        let location_id = input
            .location_id
            .as_deref()
            .filter(|v| !v.is_empty())
            .or(order.as_ref().map(|o| o.location_id.as_str()))
            .ok_or_else(|| OpsError::invalid("locationId", "Choose where the goods arrived."))?;
        let location = location_ref(session, location_id)?;
        session.require("goods_receipt.post", Scope::Branch(&location.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_receipt(session, &id);
        }
        location.require_active()?;
        let supplier_id = match &order {
            Some(order) => {
                if order.status != "approved" {
                    return Err(OpsError::conflict(
                        "Only an approved order that is still open can be received.",
                    ));
                }
                if order.branch_id != location.branch_id {
                    return Err(OpsError::invalid(
                        "locationId",
                        "Receive the order at the branch it was made for.",
                    ));
                }
                order.supplier_id.clone()
            }
            None => {
                let id = input.supplier_id.as_deref().unwrap_or_default();
                active_supplier(session, id)?;
                id.to_owned()
            }
        };
        let lines = delivered_lines(session, input, &location.branch_id)?;
        let reference = optional_text(
            input.supplier_reference.as_deref().unwrap_or_default(),
            "supplierReference",
            "Supplier reference",
            80,
        )?;
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            500,
        )?;
        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO goods_receipt(id,business_id,branch_id,location_id,device_id,supplier_id,order_id,doc_number,
                 supplier_reference,note,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![id, session.business_id, location.branch_id, location.id, session.device_id, supplier_id, order_id,
                next_number(session, "goods_receipt", "1=1", "GRN")?, reference, note, session.user_id, session.now,
                session.today],
        )?;
        for (index, line) in lines.iter().enumerate() {
            let line_id = new_id()?;
            session.connection().execute(
                "INSERT INTO goods_receipt_line(id,business_id,receipt_id,line_no,order_line_id,product_id,product_unit_id,
                     unit_name,factor_num,factor_den,entered_qty,qty_base,damaged_base,unit_cost_minor,difference_note)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                params![line_id, session.business_id, id, index as i64 + 1, line.order_line_id, line.unit.product_id,
                    line.unit.product_unit_id, line.unit.unit_name, line.unit.factor_num, line.unit.factor_den,
                    line.entered, line.accepted, line.damaged, line.cost, line.note],
            )?;
            if line.accepted > 0 {
                stock::post_goods_receipt(
                    session,
                    &location.id,
                    &line.unit.product_id,
                    line.accepted,
                    &id,
                    &line_id,
                )?;
            }
        }
        let done = load_receipt(session, &id)?;
        session.audit(
            "goods_receipt.posted",
            "goods_receipt",
            Some(&id),
            Some(&done.branch_id),
            Some(&note),
            None,
            Some(receipt_json(&done)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(done)
    })
}

/// Undoes a delivery recorded by mistake, if nothing was invoiced or sent back
/// and the stock is still there. Goods that really go back use a supplier return.
pub fn reverse_receipt(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<Receipt> {
    context::write(db, actor, "Reverse delivery", |session| {
        let before = load_receipt(session, id)?;
        session.require("goods_receipt.reverse", Scope::Branch(&before.branch_id))?;
        let reason = text(reason, "reason", "Reason", 240)?;
        if before.is_reversed {
            return Err(OpsError::conflict("This delivery is already reversed."));
        }
        if !before.can_reverse {
            return Err(OpsError::conflict(
                "Part of this delivery was invoiced or sent back. Reverse the invoice first, or return the goods.",
            ));
        }
        session.connection().execute(
            "INSERT INTO goods_receipt_reversal(id,business_id,receipt_id,reason,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![new_id()?, session.business_id, id, reason, session.user_id, session.now, session.today],
        )?;
        let location = location_ref(session, &before.location_id)?;
        stock::reverse_movements(session, &location, "goods_receipt", id)?;
        session.audit(
            "goods_receipt.reversed",
            "goods_receipt",
            Some(id),
            Some(&before.branch_id),
            Some(&reason),
            Some(receipt_json(&before)),
            Some(json!({"status": "reversed"})),
        )?;
        load_receipt(session, id)
    })
}

/// Deliveries without their lines, newest first.
pub fn list_receipts(
    db: &Database,
    actor: &Actor,
    filter: &PurchaseFilter,
) -> Result<Page<Receipt>> {
    context::read(db, actor, |session| {
        page(
            session,
            filter,
            RECEIPT_SELECT,
            ("r", "r.supplier_reference", ""),
            |row| receipt_row(session, row),
        )
    })
}

pub fn get_receipt(db: &Database, actor: &Actor, id: &str) -> Result<Receipt> {
    context::read(db, actor, |session| {
        let receipt = load_receipt(session, id)?;
        session.require("supplier.view", Scope::Branch(&receipt.branch_id))?;
        Ok(receipt)
    })
}
