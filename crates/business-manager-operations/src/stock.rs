//! The stock ledger and the documents that post to it.
//!
//! `stock_movement` is the authority and is append-only. `stock_balance` is a
//! projection kept in the same transaction. Stock may not go negative (the
//! approved interim single-writer rule, D-04).

use std::collections::HashMap;

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, MAX_QTY_BASE, format_scaled};
use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::{OpsError, Result};

const MAX_LINES: usize = 200;

// Shared lookups ---------------------------------------------------------------

pub(crate) struct UnitRef {
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub qty_scale: u32,
    pub product_active: bool,
    pub product_unit_id: String,
    pub unit_name: String,
    pub factor_num: i64,
    pub factor_den: i64,
    pub for_sale: bool,
    pub for_purchase: bool,
}

/// A product unit that is still in use.
pub(crate) fn unit_ref(session: &Session<'_>, product_unit_id: &str) -> Result<UnitRef> {
    session
        .connection()
        .query_row(
            "SELECT p.id,p.sku,p.name,p.qty_scale,p.is_active,x.id,u.name,x.factor_num,x.factor_den,
                    x.for_sale,x.for_purchase
             FROM product_unit x
             JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
             JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
             WHERE x.business_id=?1 AND x.id=?2 AND x.is_active=1",
            params![session.business_id, product_unit_id],
            |row| {
                Ok(UnitRef {
                    product_id: row.get(0)?,
                    sku: row.get(1)?,
                    product_name: row.get(2)?,
                    qty_scale: row.get(3)?,
                    product_active: row.get(4)?,
                    product_unit_id: row.get(5)?,
                    unit_name: row.get(6)?,
                    factor_num: row.get(7)?,
                    factor_den: row.get(8)?,
                    for_sale: row.get(9)?,
                    for_purchase: row.get(10)?,
                })
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("product unit"))
}

pub(crate) struct LocationRef {
    pub id: String,
    pub name: String,
    pub branch_id: String,
    pub active: bool,
}

pub(crate) fn location_ref(session: &Session<'_>, id: &str) -> Result<LocationRef> {
    session
        .connection()
        .query_row(
            "SELECT l.id,l.name,l.branch_id,l.is_active AND b.is_active FROM location l
             JOIN branch b ON b.business_id=l.business_id AND b.id=l.branch_id
             WHERE l.business_id=?1 AND l.id=?2",
            params![session.business_id, id],
            |row| {
                Ok(LocationRef {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    branch_id: row.get(2)?,
                    active: row.get(3)?,
                })
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("location"))
}

impl LocationRef {
    pub(crate) fn require_active(&self) -> Result<()> {
        if self.active {
            Ok(())
        } else {
            Err(OpsError::conflict(format!("{} is inactive.", self.name)))
        }
    }
}

/// `{device prefix}-{kind}-{sequence}`. Numbering rules are still open (D-03),
/// so these references are provisional.
pub(crate) fn next_number(
    session: &Session<'_>,
    table: &str,
    filter: &str,
    code: &str,
) -> Result<String> {
    let start = format!("{}-{code}-", session.number_prefix);
    // The last number under this prefix is found through the unique index.
    // Longer numbers would sort before it, so past six digits they are counted.
    let last: Option<String> = session
        .connection()
        .query_row(
            &format!(
                "SELECT doc_number FROM {table} WHERE business_id=?1 AND doc_number>?2 AND doc_number<?2||':'
                 ORDER BY doc_number DESC LIMIT 1"
            ),
            params![session.business_id, start],
            |row| row.get(0),
        )
        .optional()?;
    let last = last
        .and_then(|number| number.strip_prefix(&start)?.parse::<i64>().ok())
        .filter(|number| *number < 999_999);
    let used = match last {
        Some(number) => number,
        None => session.connection().query_row(
            &format!("SELECT count(*) FROM {table} WHERE business_id=?1 AND {filter}"),
            [&session.business_id],
            |row| row.get(0),
        )?,
    };
    Ok(format!("{start}{:06}", used + 1))
}

// Ledger -----------------------------------------------------------------------

pub(crate) struct Movement<'a> {
    pub location: &'a LocationRef,
    pub product_id: &'a str,
    pub qty_base: i64,
    pub movement_type: &'a str,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub source_line_id: &'a str,
    pub reverses_id: Option<&'a str>,
}

pub(crate) fn on_hand(session: &Session<'_>, location_id: &str, product_id: &str) -> Result<i64> {
    Ok(session
        .connection()
        .query_row(
            "SELECT on_hand_base FROM stock_balance WHERE business_id=?1 AND location_id=?2 AND product_id=?3",
            params![session.business_id, location_id, product_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// The only way anything reaches the ledger. Appends the movement and moves the
/// balance in the caller's transaction, refusing to go below zero.
pub(crate) fn post(session: &Session<'_>, movement: &Movement<'_>) -> Result<String> {
    let available = on_hand(session, &movement.location.id, movement.product_id)?;
    let next = available
        .checked_add(movement.qty_base)
        .filter(|v| *v <= MAX_QTY_BASE)
        .ok_or_else(|| {
            OpsError::invalid("quantity", "The stock balance would become too large.")
        })?;
    if next < 0 {
        let (name, scale, symbol): (String, u32, String) = session.connection().query_row(
            "SELECT p.name,p.qty_scale,u.symbol FROM product p
             JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
             WHERE p.business_id=?1 AND p.id=?2",
            params![session.business_id, movement.product_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        return Err(OpsError::InsufficientStock(format!(
            "Not enough stock of {name} at {}: {} {symbol} available.",
            movement.location.name,
            amounts::format_scaled(available, scale)
        )));
    }
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO stock_movement(id,business_id,branch_id,location_id,device_id,product_id,qty_base,
             movement_type,source_type,source_id,source_line_id,reverses_id,actor_user_id,occurred_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![id, session.business_id, movement.location.branch_id, movement.location.id,
            session.device_id, movement.product_id, movement.qty_base, movement.movement_type,
            movement.source_type, movement.source_id, movement.source_line_id, movement.reverses_id,
            session.user_id, session.now, session.today],
    )?;
    session.connection().execute(
        "INSERT INTO stock_balance(business_id,location_id,product_id,on_hand_base,last_movement_id)
         VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT(business_id,location_id,product_id)
         DO UPDATE SET on_hand_base=?4,last_movement_id=?5",
        params![session.business_id, movement.location.id, movement.product_id, next, id],
    )?;
    Ok(id)
}

/// Issues sold stock inside the sale's own transaction. The caller must have
/// authorised the sale.
pub fn post_sale_issue(
    session: &Session<'_>,
    location_id: &str,
    product_id: &str,
    qty_base: i64,
    sale_id: &str,
    sale_line_id: &str,
) -> Result<String> {
    external(
        session,
        location_id,
        product_id,
        qty_base,
        -1,
        "sale",
        "sale",
        sale_id,
        sale_line_id,
    )
}

/// Puts returned goods back into stock inside the return's own transaction.
pub fn post_sale_return(
    session: &Session<'_>,
    location_id: &str,
    product_id: &str,
    qty_base: i64,
    return_id: &str,
    return_line_id: &str,
) -> Result<String> {
    external(
        session,
        location_id,
        product_id,
        qty_base,
        1,
        "sale_return",
        "sale_return",
        return_id,
        return_line_id,
    )
}

/// Puts a supplier's delivery into stock inside the delivery's own transaction.
pub(crate) fn post_goods_receipt(
    session: &Session<'_>,
    location_id: &str,
    product_id: &str,
    qty_base: i64,
    receipt_id: &str,
    receipt_line_id: &str,
) -> Result<String> {
    external(
        session,
        location_id,
        product_id,
        qty_base,
        1,
        "receipt",
        "goods_receipt",
        receipt_id,
        receipt_line_id,
    )
}

/// Takes goods sent back to a supplier out of stock.
pub(crate) fn post_supplier_return(
    session: &Session<'_>,
    location_id: &str,
    product_id: &str,
    qty_base: i64,
    return_id: &str,
    return_line_id: &str,
) -> Result<String> {
    external(
        session,
        location_id,
        product_id,
        qty_base,
        -1,
        "supplier_return",
        "supplier_return",
        return_id,
        return_line_id,
    )
}

/// Posts the opposite of every movement a source made. The originals stay.
pub(crate) fn reverse_movements(
    session: &Session<'_>,
    location: &LocationRef,
    source_type: &str,
    source_id: &str,
) -> Result<()> {
    let mut movements: Vec<(String, String, i64, String)> = {
        let mut statement = session.connection().prepare(
            "SELECT id,product_id,qty_base,source_line_id FROM stock_movement
             WHERE business_id=?1 AND source_type=?2 AND source_id=?3
               AND movement_type<>'reversal' ORDER BY rowid",
        )?;
        let rows = statement.query_map(
            params![session.business_id, source_type, source_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // Put additions back first, so lines for the same product cannot trip the zero check.
    movements.sort_by_key(|m| m.2 > 0);
    for (movement_id, product_id, qty_base, line_id) in movements {
        post(
            session,
            &Movement {
                location,
                product_id: &product_id,
                qty_base: -qty_base,
                movement_type: "reversal",
                source_type,
                source_id,
                source_line_id: &line_id,
                reverses_id: Some(&movement_id),
            },
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn external(
    session: &Session<'_>,
    location_id: &str,
    product_id: &str,
    qty_base: i64,
    sign: i64,
    movement_type: &str,
    source_type: &str,
    source_id: &str,
    source_line_id: &str,
) -> Result<String> {
    if qty_base <= 0 {
        return Err(OpsError::invalid(
            "quantity",
            "Quantity must be above zero.",
        ));
    }
    let location = location_ref(session, location_id)?;
    location.require_active()?;
    post(
        session,
        &Movement {
            location: &location,
            product_id,
            qty_base: sign * qty_base,
            movement_type,
            source_type,
            source_id,
            source_line_id,
            reverses_id: None,
        },
    )
}

/// Replaces the projection with what the ledger says.
pub fn rebuild_balances(connection: &Connection, business_id: &str) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM stock_balance WHERE business_id=?1",
        [business_id],
    )?;
    connection.execute(
        "INSERT INTO stock_balance(business_id,location_id,product_id,on_hand_base,last_movement_id)
         SELECT m.business_id,m.location_id,m.product_id,sum(m.qty_base),
                (SELECT x.id FROM stock_movement x WHERE x.business_id=m.business_id
                   AND x.location_id=m.location_id AND x.product_id=m.product_id ORDER BY x.rowid DESC LIMIT 1)
         FROM stock_movement m WHERE m.business_id=?1
         GROUP BY m.business_id,m.location_id,m.product_id",
        [business_id],
    )?;
    Ok(())
}

/// Number of location/product pairs where the projection differs from the ledger.
pub fn balance_mismatches(connection: &Connection, business_id: &str) -> rusqlite::Result<i64> {
    connection.query_row(
        "WITH ledger AS (
             SELECT location_id,product_id,sum(qty_base) AS total FROM stock_movement
             WHERE business_id=?1 GROUP BY location_id,product_id),
         cached AS (SELECT location_id,product_id,on_hand_base AS total FROM stock_balance WHERE business_id=?1)
         SELECT count(*) FROM (
             SELECT * FROM (SELECT * FROM ledger EXCEPT SELECT * FROM cached)
             UNION ALL
             SELECT * FROM (SELECT * FROM cached EXCEPT SELECT * FROM ledger))",
        [business_id],
        |row| row.get(0),
    )
}

// Balances and history ---------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BalanceFilter {
    pub location_id: Option<String>,
    pub search: Option<String>,
    /// One row per product, added up over the permitted locations.
    #[serde(default)]
    pub by_product: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub product_active: bool,
    pub location_id: Option<String>,
    pub location_name: Option<String>,
    pub branch_name: Option<String>,
    pub on_hand: String,
    pub unit: String,
    /// For example `2 ctn + 5 pc`, when a larger unit divides evenly.
    pub equivalent: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalancePage {
    pub items: Vec<Balance>,
    pub has_more: bool,
}

/// The largest unit of a product as `(symbol, scaled base units per unit)`.
fn largest_unit(session: &Session<'_>, product_id: &str) -> Result<Option<(String, i64)>> {
    let mut statement = session.connection().prepare_cached(
        "SELECT u.symbol,x.factor_num,x.factor_den,p.qty_scale FROM product_unit x
         JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
         JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
         WHERE x.business_id=?1 AND x.product_id=?2 AND x.is_active=1 AND x.is_base=0",
    )?;
    let mut rows = statement.query(params![session.business_id, product_id])?;
    let mut best: Option<(String, i64)> = None;
    while let Some(row) = rows.next()? {
        let (symbol, num, den, scale): (String, i64, i64, u32) =
            (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        let one = 10_i64.pow(scale);
        let scaled = i128::from(num) * i128::from(one);
        let Ok(per_unit) = i64::try_from(scaled / i128::from(den)) else {
            continue;
        };
        if scaled % i128::from(den) == 0
            && per_unit > one
            && best.as_ref().is_none_or(|b| per_unit > b.1)
        {
            best = Some((symbol, per_unit));
        }
    }
    Ok(best)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LowStock {
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub on_hand: String,
    pub reorder_level: String,
    /// Ordered from suppliers and not delivered yet.
    pub on_order: String,
}

/// Active products at or below their reorder level, counting only the
/// locations this user may see. The emptiest come first.
pub(crate) const LOW_STOCK: &str = "SELECT * FROM (
    SELECT p.id,p.sku,p.name,u.symbol,p.qty_scale,p.reorder_base,
      COALESCE((SELECT sum(s.on_hand_base) FROM stock_balance s JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
        WHERE s.business_id=p.business_id AND s.product_id=p.id AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))),0) AS on_hand,
      COALESCE((SELECT sum(max(n.qty_base-COALESCE((SELECT sum(d.qty_base+d.damaged_base) FROM goods_receipt_line_state d
          WHERE d.business_id=n.business_id AND d.order_line_id=n.id),0),0)) FROM purchase_order_line n
        JOIN purchase_order o ON o.business_id=n.business_id AND o.id=n.order_id AND o.status='approved'
        WHERE n.business_id=p.business_id AND n.product_id=p.id AND (?2 OR o.branch_id IN (SELECT value FROM json_each(?3)))),0) AS on_order
    FROM product p JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
    WHERE p.business_id=?1 AND p.is_active=1 AND p.reorder_base IS NOT NULL
  ) WHERE on_hand<=reorder_base";

pub fn low_stock(db: &Database, actor: &Actor) -> Result<Vec<LowStock>> {
    context::read(db, actor, |session| {
        session.require("stock.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["stock.view"]);
        let mut statement = session.connection().prepare(&format!(
            "{LOW_STOCK} ORDER BY on_hand*1.0/reorder_base,lower(name),id LIMIT 500"
        ))?;
        let rows = statement.query_map(params![session.business_id, all, branches], |row| {
            let scale: u32 = row.get(4)?;
            Ok(LowStock {
                product_id: row.get(0)?,
                sku: row.get(1)?,
                product_name: row.get(2)?,
                unit: row.get(3)?,
                reorder_level: format_scaled(row.get(5)?, scale),
                on_hand: format_scaled(row.get(6)?, scale),
                on_order: format_scaled(row.get(7)?, scale),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

pub fn list_balances(db: &Database, actor: &Actor, filter: &BalanceFilter) -> Result<BalancePage> {
    const LIMIT: usize = 500;
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let location = filter.location_id.as_deref().filter(|l| !l.is_empty());
    context::read(db, actor, |session| {
        session.require("stock.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["stock.view"]);
        let (columns, group) = if filter.by_product {
            ("NULL,NULL,NULL,sum(s.on_hand_base)", "GROUP BY p.id")
        } else {
            ("l.id,l.name,b.name,s.on_hand_base", "")
        };
        let sql = format!(
            "SELECT p.id,p.sku,p.name,p.is_active,p.qty_scale,u.symbol,{columns}
             FROM stock_balance s
             JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
             JOIN branch b ON b.business_id=l.business_id AND b.id=l.branch_id
             JOIN product p ON p.business_id=s.business_id AND p.id=s.product_id
             JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
             WHERE s.business_id=?1 AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR l.id=?4)
               AND (?5 IS NULL OR instr(lower(p.sku),?5)>0 OR instr(lower(p.name),?5)>0)
               AND s.on_hand_base<>0
             {group}
             ORDER BY lower(p.name),p.id,lower(l.name) LIMIT ?6"
        );
        let mut statement = session.connection().prepare(&sql)?;
        let mut rows = statement.query(params![
            session.business_id,
            all,
            branches,
            location,
            search,
            LIMIT as i64 + 1
        ])?;
        let mut largest: HashMap<String, Option<(String, i64)>> = HashMap::new();
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            let product_id: String = row.get(0)?;
            let scale: u32 = row.get(4)?;
            let unit: String = row.get(5)?;
            let on_hand: i64 = row.get(9)?;
            if !largest.contains_key(&product_id) {
                largest.insert(product_id.clone(), largest_unit(session, &product_id)?);
            }
            let equivalent = largest[&product_id]
                .as_ref()
                .and_then(|(symbol, per_unit)| {
                    (on_hand >= *per_unit).then(|| {
                        let rest = on_hand % per_unit;
                        let whole = on_hand / per_unit;
                        if rest == 0 {
                            format!("{whole} {symbol}")
                        } else {
                            format!(
                                "{whole} {symbol} + {} {unit}",
                                amounts::format_scaled(rest, scale)
                            )
                        }
                    })
                });
            items.push(Balance {
                sku: row.get(1)?,
                product_name: row.get(2)?,
                product_active: row.get(3)?,
                location_id: row.get(6)?,
                location_name: row.get(7)?,
                branch_name: row.get(8)?,
                on_hand: amounts::format_scaled(on_hand, scale),
                product_id,
                unit,
                equivalent,
            });
        }
        let has_more = items.len() > LIMIT;
        items.truncate(LIMIT);
        Ok(BalancePage { items, has_more })
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionItem {
    pub product_id: String,
    pub on_hand: String,
}

/// What a location held when a count sheet was opened. `as_of` fixes the cut-off.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub as_of: i64,
    pub items: Vec<PositionItem>,
}

pub fn stock_position(db: &Database, actor: &Actor, location_id: &str) -> Result<Position> {
    context::read(db, actor, |session| {
        let location = location_ref(session, location_id)?;
        if !session.allows("stock.count", Scope::Branch(&location.branch_id)) {
            session.require("stock.view", Scope::Branch(&location.branch_id))?;
        }
        let as_of: i64 = session.connection().query_row(
            "SELECT COALESCE(max(rowid),0) FROM stock_movement WHERE business_id=?1",
            [&session.business_id],
            |row| row.get(0),
        )?;
        let mut statement = session.connection().prepare(
            "SELECT s.product_id,s.on_hand_base,p.qty_scale FROM stock_balance s
             JOIN product p ON p.business_id=s.business_id AND p.id=s.product_id
             WHERE s.business_id=?1 AND s.location_id=?2 AND s.on_hand_base<>0",
        )?;
        let items = statement
            .query_map(params![session.business_id, location_id], |row| {
                Ok(PositionItem {
                    product_id: row.get(0)?,
                    on_hand: amounts::format_scaled(row.get(1)?, row.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Position { as_of, items })
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MovementFilter {
    pub location_id: Option<String>,
    pub product_id: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementRow {
    pub id: String,
    pub local_time: String,
    pub movement_type: String,
    pub location_name: String,
    pub sku: String,
    pub product_name: String,
    pub quantity: String,
    pub unit: String,
    pub source_number: String,
    pub actor_name: String,
    pub is_reversed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementPage {
    pub items: Vec<MovementRow>,
    pub has_more: bool,
}

pub fn list_movements(
    db: &Database,
    actor: &Actor,
    filter: &MovementFilter,
) -> Result<MovementPage> {
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    let offset = filter.offset.unwrap_or(0);
    let location = filter.location_id.as_deref().filter(|v| !v.is_empty());
    let product = filter.product_id.as_deref().filter(|v| !v.is_empty());
    context::read(db, actor, |session| {
        session.require("stock.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["stock.view"]);
        let mut statement = session.connection().prepare(
            "SELECT m.id,strftime('%Y-%m-%d %H:%M',m.occurred_at,'localtime'),m.movement_type,l.name,p.sku,p.name,
                    m.qty_base,p.qty_scale,u.symbol,
                    COALESCE(
                      CASE m.source_type
                        WHEN 'stock_document' THEN (SELECT doc_number FROM stock_document d WHERE d.business_id=m.business_id AND d.id=m.source_id)
                        WHEN 'stock_transfer' THEN (SELECT doc_number FROM stock_transfer t WHERE t.business_id=m.business_id AND t.id=m.source_id)
                        WHEN 'stock_transfer_receipt' THEN (SELECT t.doc_number FROM stock_transfer_receipt r
                              JOIN stock_transfer t ON t.business_id=r.business_id AND t.id=r.transfer_id
                              WHERE r.business_id=m.business_id AND r.id=m.source_id)
                        WHEN 'sale' THEN (SELECT doc_number FROM sale o WHERE o.business_id=m.business_id AND o.id=m.source_id)
                        WHEN 'goods_receipt' THEN (SELECT doc_number FROM goods_receipt o WHERE o.business_id=m.business_id AND o.id=m.source_id)
                        WHEN 'supplier_return' THEN (SELECT doc_number FROM supplier_return o WHERE o.business_id=m.business_id AND o.id=m.source_id)
                        WHEN 'sale_return' THEN (SELECT doc_number FROM sale_return o WHERE o.business_id=m.business_id AND o.id=m.source_id)
                      END, m.source_type),
                    COALESCE(a.display_name,'Unknown'),
                    EXISTS(SELECT 1 FROM stock_movement v WHERE v.business_id=m.business_id AND v.reverses_id=m.id)
             FROM stock_movement m
             JOIN location l ON l.business_id=m.business_id AND l.id=m.location_id
             JOIN product p ON p.business_id=m.business_id AND p.id=m.product_id
             JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
             LEFT JOIN app_user a ON a.business_id=m.business_id AND a.id=m.actor_user_id
             WHERE m.business_id=?1 AND (?2 OR m.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR m.location_id=?4) AND (?5 IS NULL OR m.product_id=?5)
             ORDER BY m.rowid DESC LIMIT ?6 OFFSET ?7",
        )?;
        let mut items = statement
            .query_map(
                params![
                    session.business_id,
                    all,
                    branches,
                    location,
                    product,
                    i64::from(limit) + 1,
                    i64::from(offset)
                ],
                |row| {
                    Ok(MovementRow {
                        id: row.get(0)?,
                        local_time: row.get(1)?,
                        movement_type: row.get(2)?,
                        location_name: row.get(3)?,
                        sku: row.get(4)?,
                        product_name: row.get(5)?,
                        quantity: amounts::format_scaled(row.get(6)?, row.get(7)?),
                        unit: row.get(8)?,
                        source_number: row.get(9)?,
                        actor_name: row.get(10)?,
                        is_reversed: row.get(11)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(MovementPage { items, has_more })
    })
}

// Documents --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentType {
    Opening,
    Receipt,
    Adjustment,
    Count,
}

impl DocumentType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Receipt => "receipt",
            Self::Adjustment => "adjustment",
            Self::Count => "count",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Opening => "OPN",
            Self::Receipt => "RCV",
            Self::Adjustment => "ADJ",
            Self::Count => "CNT",
        }
    }

    fn permission(self) -> &'static str {
        match self {
            Self::Opening => "stock.opening",
            Self::Receipt => "stock.receive",
            Self::Adjustment => "stock.adjust.create",
            Self::Count => "stock.count",
        }
    }

    fn needs_approval(self) -> bool {
        matches!(self, Self::Adjustment | Self::Count)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LineInput {
    pub product_unit_id: String,
    /// In the chosen unit. For a count, the quantity counted.
    pub quantity: String,
    /// Recorded for later costing; nothing is valued from it yet (D-27).
    pub unit_cost: Option<String>,
    /// Adjustments only: `increase` or `decrease`.
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentInput {
    pub doc_type: DocumentType,
    pub location_id: String,
    pub supplier_name: Option<String>,
    pub reference: Option<String>,
    pub reason: Option<String>,
    pub lines: Vec<LineInput>,
    /// The owner may record and approve their own adjustment or count in one step.
    #[serde(default)]
    pub post_now: bool,
    /// Counts only: the `as_of` of the position the count sheet was opened with.
    pub counted_as_of: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentLine {
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub entered_quantity: String,
    /// Signed effect on stock, in the base unit.
    pub quantity: String,
    pub base_unit: String,
    pub expected: Option<String>,
    pub counted: Option<String>,
    pub unit_cost: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub id: String,
    pub number: String,
    pub doc_type: String,
    pub status: String,
    pub location_id: String,
    pub location_name: String,
    pub supplier_name: String,
    pub reference: String,
    pub reason: String,
    pub business_date: String,
    pub created_by_name: String,
    pub decided_by_name: Option<String>,
    pub decision_note: Option<String>,
    pub reversed_by_name: Option<String>,
    pub reversal_reason: Option<String>,
    pub line_count: i64,
    pub lines: Vec<DocumentLine>,
    pub can_approve: bool,
    pub can_reject: bool,
    pub can_reverse: bool,
}

const DOCUMENT_SELECT: &str = "
  SELECT d.id,d.doc_number,d.doc_type,d.status,d.location_id,l.name,d.supplier_name,d.reference,d.reason,
         d.business_date,COALESCE(c.display_name,'Unknown'),x.display_name,d.decision_note,v.display_name,
         d.reversal_reason,
         (SELECT count(*) FROM stock_document_line n WHERE n.business_id=d.business_id AND n.document_id=d.id),
         d.branch_id,d.created_by
  FROM stock_document d
  JOIN location l ON l.business_id=d.business_id AND l.id=d.location_id
  LEFT JOIN app_user c ON c.business_id=d.business_id AND c.id=d.created_by
  LEFT JOIN app_user x ON x.business_id=d.business_id AND x.id=d.decided_by
  LEFT JOIN app_user v ON v.business_id=d.business_id AND v.id=d.reversed_by";

/// Returns the document with its branch and creator, which drive authorisation.
fn document_row(
    session: &Session<'_>,
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(Document, String, String)> {
    let status: String = row.get(3)?;
    let branch_id: String = row.get(16)?;
    let created_by: String = row.get(17)?;
    let pending = status == "pending";
    let own = created_by == session.user_id;
    let approver = session.allows("stock.adjust.approve", Scope::Branch(&branch_id));
    let document = Document {
        id: row.get(0)?,
        number: row.get(1)?,
        doc_type: row.get(2)?,
        location_id: row.get(4)?,
        location_name: row.get(5)?,
        supplier_name: row.get(6)?,
        reference: row.get(7)?,
        reason: row.get(8)?,
        business_date: row.get(9)?,
        created_by_name: row.get(10)?,
        decided_by_name: row.get(11)?,
        decision_note: row.get(12)?,
        reversed_by_name: row.get(13)?,
        reversal_reason: row.get(14)?,
        line_count: row.get(15)?,
        lines: Vec::new(),
        can_approve: pending && approver && (session.in_charge || !own),
        can_reject: pending && (approver || own),
        can_reverse: status == "posted"
            && session.allows("stock.reverse", Scope::Branch(&branch_id)),
        status,
    };
    Ok((document, branch_id, created_by))
}

fn load_document(session: &Session<'_>, id: &str) -> Result<(Document, String, String)> {
    let (mut document, branch_id, created_by) = session
        .connection()
        .query_row(
            &format!("{DOCUMENT_SELECT} WHERE d.business_id=?1 AND d.id=?2"),
            params![session.business_id, id],
            |row| document_row(session, row),
        )
        .optional()?
        .ok_or(OpsError::NotFound("stock document"))?;
    let show_cost = session.allows("price.view", Scope::Any);
    let mut statement = session.connection().prepare(
        "SELECT p.sku,p.name,n.unit_name,n.entered_qty,n.qty_base,p.qty_scale,u.symbol,
                n.expected_base,n.counted_base,n.unit_cost_minor
         FROM stock_document_line n
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE n.business_id=?1 AND n.document_id=?2 ORDER BY n.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let scale: u32 = row.get(5)?;
        let format = |value: Option<i64>| value.map(|v| amounts::format_scaled(v, scale));
        let cost: Option<i64> = row.get(9)?;
        document.lines.push(DocumentLine {
            sku: row.get(0)?,
            product_name: row.get(1)?,
            unit_name: row.get(2)?,
            entered_quantity: row.get(3)?,
            quantity: amounts::format_scaled(row.get(4)?, scale),
            base_unit: row.get(6)?,
            expected: format(row.get(7)?),
            counted: format(row.get(8)?),
            unit_cost: match cost {
                Some(minor) if show_cost => Some(amounts::format_money(minor, &session.currency)?),
                _ => None,
            },
        });
    }
    Ok((document, branch_id, created_by))
}

struct PreparedLine {
    unit: UnitRef,
    entered: String,
    qty_base: i64,
    expected: Option<i64>,
    counted: Option<i64>,
    unit_cost: Option<i64>,
}

/// Whether any movement for this product here still counts (not reversed).
fn has_live_history(session: &Session<'_>, location_id: &str, product_id: &str) -> Result<bool> {
    Ok(session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM stock_movement m
           WHERE m.business_id=?1 AND m.location_id=?2 AND m.product_id=?3 AND m.movement_type<>'reversal'
             AND NOT EXISTS(SELECT 1 FROM stock_movement v WHERE v.business_id=m.business_id AND v.reverses_id=m.id))",
        params![session.business_id, location_id, product_id],
        |row| row.get(0),
    )?)
}

fn prepare_lines(
    session: &Session<'_>,
    input: &DocumentInput,
    location: &LocationRef,
) -> Result<Vec<PreparedLine>> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
    }
    let cut_off = match (input.doc_type, input.counted_as_of) {
        (DocumentType::Count, Some(as_of)) if as_of >= 0 => Some(as_of),
        (DocumentType::Count, _) => {
            return Err(OpsError::invalid(
                "countedAsOf",
                "Reopen the count sheet and count again.",
            ));
        }
        _ => None,
    };
    let mut lines: Vec<PreparedLine> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let unit = unit_ref(session, &line.product_unit_id)?;
        let new_stock = matches!(
            input.doc_type,
            DocumentType::Opening | DocumentType::Receipt
        );
        if new_stock && !unit.product_active {
            return Err(OpsError::conflict(format!(
                "{} is inactive.",
                unit.product_name
            )));
        }
        if input.doc_type == DocumentType::Receipt && !unit.for_purchase {
            return Err(OpsError::invalid(
                "productUnitId",
                format!("{} is not bought in {}.", unit.product_name, unit.unit_name),
            ));
        }
        if matches!(input.doc_type, DocumentType::Opening | DocumentType::Count)
            && lines.iter().any(|l| l.unit.product_id == unit.product_id)
        {
            return Err(OpsError::invalid(
                "lines",
                format!("{} is listed twice.", unit.product_name),
            ));
        }
        let quantity = amounts::to_base(
            &line.quantity,
            unit.factor_num,
            unit.factor_den,
            unit.qty_scale,
            "quantity",
        )?;
        if quantity == 0 && input.doc_type != DocumentType::Count {
            return Err(OpsError::invalid(
                "quantity",
                "Quantities must be above zero.",
            ));
        }
        let (mut expected, mut counted) = (None, None);
        let qty_base = match input.doc_type {
            DocumentType::Opening => {
                if has_live_history(session, &location.id, &unit.product_id)? {
                    return Err(OpsError::conflict(format!(
                        "{} already has stock history at {}. Use a receipt, count or adjustment.",
                        unit.product_name, location.name
                    )));
                }
                quantity
            }
            DocumentType::Receipt => quantity,
            DocumentType::Adjustment => match line.direction.as_deref() {
                Some("increase") => quantity,
                Some("decrease") => -quantity,
                _ => {
                    return Err(OpsError::invalid(
                        "direction",
                        "Choose increase or decrease.",
                    ));
                }
            },
            DocumentType::Count => {
                // Expected stock as it stood when the count sheet was opened.
                let since: i64 = session.connection().query_row(
                    "SELECT COALESCE(sum(qty_base),0) FROM stock_movement
                     WHERE business_id=?1 AND location_id=?2 AND product_id=?3 AND rowid>?4",
                    params![session.business_id, location.id, unit.product_id, cut_off],
                    |row| row.get(0),
                )?;
                let then = on_hand(session, &location.id, &unit.product_id)? - since;
                expected = Some(then);
                counted = Some(quantity);
                quantity - then
            }
        };
        let unit_cost = match line
            .unit_cost
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some(cost) if new_stock => {
                Some(amounts::parse_money(cost, &session.currency, "unitCost")?)
            }
            _ => None,
        };
        lines.push(PreparedLine {
            entered: line.quantity.trim().to_owned(),
            unit,
            qty_base,
            expected,
            counted,
            unit_cost,
        });
    }
    Ok(lines)
}

fn post_document(
    session: &Session<'_>,
    document_id: &str,
    location: &LocationRef,
    kind: &str,
) -> Result<()> {
    location.require_active()?;
    let movement_type = match kind {
        "count" => "adjustment",
        other => other,
    };
    let lines: Vec<(String, String, i64)> = {
        let mut statement = session.connection().prepare(
            "SELECT id,product_id,qty_base FROM stock_document_line
             WHERE business_id=?1 AND document_id=?2 ORDER BY line_no",
        )?;
        let rows = statement.query_map(params![session.business_id, document_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (line_id, product_id, qty_base) in lines {
        if qty_base == 0 {
            continue;
        }
        post(
            session,
            &Movement {
                location,
                product_id: &product_id,
                qty_base,
                movement_type,
                source_type: "stock_document",
                source_id: document_id,
                source_line_id: &line_id,
                reverses_id: None,
            },
        )?;
    }
    Ok(())
}

fn document_json(document: &Document) -> serde_json::Value {
    json!({
        "number": document.number, "type": document.doc_type, "status": document.status,
        "location": document.location_name, "supplier": document.supplier_name,
        "reference": document.reference,
        "lines": document.lines.iter().map(|l| json!({
            "sku": l.sku, "entered": format!("{} {}", l.entered_quantity, l.unit_name),
            "change": format!("{} {}", l.quantity, l.base_unit),
            "expected": l.expected, "counted": l.counted,
        })).collect::<Vec<_>>(),
    })
}

pub fn create_document(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &DocumentInput,
) -> Result<Document> {
    let operation = match input.doc_type {
        DocumentType::Opening => "Record opening stock",
        DocumentType::Receipt => "Receive stock",
        DocumentType::Adjustment => "Request stock adjustment",
        DocumentType::Count => "Submit stock count",
    };
    context::write(db, actor, operation, |session| {
        let location = location_ref(session, &input.location_id)?;
        let scope = Scope::Branch(&location.branch_id);
        session.require(input.doc_type.permission(), scope)?;
        if let Some(id) = session.replay(request_id, input)? {
            return Ok(load_document(session, &id)?.0);
        }
        let document = insert_document(session, input, &location)?;
        session.remember(request_id, input, &document.id)?;
        Ok(document)
    })
}

/// The same, inside the caller's transaction, which must have checked the permission.
pub(crate) fn insert_document(
    session: &Session<'_>,
    input: &DocumentInput,
    location: &LocationRef,
) -> Result<Document> {
    location.require_active()?;
    let immediate = input.post_now && input.doc_type.needs_approval();
    if immediate && !session.in_charge {
        return Err(OpsError::Denied {
            permission: "stock.adjust.approve".to_owned(),
            message: "Someone else must approve your adjustment or count.".to_owned(),
        });
    }
    let reason = optional_text(
        input.reason.as_deref().unwrap_or_default(),
        "reason",
        "Reason",
        240,
    )?;
    if input.doc_type == DocumentType::Adjustment && reason.is_empty() {
        return Err(OpsError::invalid(
            "reason",
            "Give a reason for the adjustment.",
        ));
    }
    let supplier = optional_text(
        input.supplier_name.as_deref().unwrap_or_default(),
        "supplierName",
        "Supplier",
        160,
    )?;
    let reference = optional_text(
        input.reference.as_deref().unwrap_or_default(),
        "reference",
        "Reference",
        80,
    )?;
    let lines = prepare_lines(session, input, location)?;

    let kind = input.doc_type.as_str();
    let status = if input.doc_type.needs_approval() && !immediate {
        "pending"
    } else {
        "posted"
    };
    let number = next_number(
        session,
        "stock_document",
        &format!("doc_type='{kind}'"),
        input.doc_type.code(),
    )?;
    let id = new_id()?;
    let decided = immediate.then_some((session.user_id.as_str(), session.now.as_str()));
    session.connection().execute(
            "INSERT INTO stock_document(id,business_id,branch_id,location_id,device_id,doc_type,doc_number,status,
                 supplier_name,reference,reason,created_by,created_at,business_date,decided_by,decided_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![id, session.business_id, location.branch_id, location.id, session.device_id, kind, number,
                status, supplier, reference, reason, session.user_id, session.now, session.today,
                decided.map(|d| d.0), decided.map(|d| d.1)],
        )?;
    for (index, line) in lines.iter().enumerate() {
        session.connection().execute(
                "INSERT INTO stock_document_line(id,business_id,document_id,line_no,product_id,product_unit_id,
                     unit_name,factor_num,factor_den,entered_qty,qty_base,expected_base,counted_base,unit_cost_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![new_id()?, session.business_id, id, index as i64 + 1, line.unit.product_id,
                    line.unit.product_unit_id, line.unit.unit_name, line.unit.factor_num, line.unit.factor_den,
                    line.entered, line.qty_base, line.expected, line.counted, line.unit_cost],
            )?;
    }
    if status == "posted" {
        post_document(session, &id, location, kind)?;
    }
    let document = load_document(session, &id)?.0;
    let action = match (input.doc_type, status) {
        (DocumentType::Opening, _) => "stock.opening_posted",
        (DocumentType::Receipt, _) => "stock.receipt_posted",
        (DocumentType::Adjustment, "pending") => "stock.adjustment_requested",
        (DocumentType::Adjustment, _) => "stock.adjustment_posted",
        (DocumentType::Count, "pending") => "stock.count_submitted",
        (DocumentType::Count, _) => "stock.count_posted",
    };
    session.audit(
        action,
        "stock_document",
        Some(&id),
        Some(&location.branch_id),
        Some(&reason),
        None,
        Some(document_json(&document)),
    )?;
    Ok(document)
}

pub fn approve_document(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    note: Option<&str>,
) -> Result<Document> {
    context::write(db, actor, "Approve stock request", |session| {
        let (document, branch_id, created_by) = load_document(session, id)?;
        session.require("stock.adjust.approve", Scope::Branch(&branch_id))?;
        if document.status != "pending" {
            return Err(OpsError::conflict("This request has already been decided."));
        }
        if created_by == session.user_id && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "stock.adjust.approve".to_owned(),
                message: "You cannot approve your own adjustment or count.".to_owned(),
            });
        }
        let note = optional_text(note.unwrap_or_default(), "note", "Note", 240)?;
        let location = location_ref(session, &document.location_id)?;
        session.connection().execute(
            "UPDATE stock_document SET status='posted',decided_by=?3,decided_at=?4,decision_note=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.user_id, session.now, note],
        )?;
        post_document(session, id, &location, &document.doc_type)?;
        let after = load_document(session, id)?.0;
        let action = if after.doc_type == "count" {
            "stock.count_posted"
        } else {
            "stock.adjustment_posted"
        };
        session.audit(
            action,
            "stock_document",
            Some(id),
            Some(&branch_id),
            Some(&note),
            Some(json!({"status": "pending"})),
            Some(document_json(&after)),
        )?;
        Ok(after)
    })
}

pub fn reject_document(db: &mut Database, actor: &Actor, id: &str, note: &str) -> Result<Document> {
    context::write(db, actor, "Reject stock request", |session| {
        let (document, branch_id, created_by) = load_document(session, id)?;
        // The requester may withdraw their own request.
        if created_by != session.user_id {
            session.require("stock.adjust.approve", Scope::Branch(&branch_id))?;
        }
        if document.status != "pending" {
            return Err(OpsError::conflict("This request has already been decided."));
        }
        let note = text(note, "note", "Reason", 240)?;
        session.connection().execute(
            "UPDATE stock_document SET status='rejected',decided_by=?3,decided_at=?4,decision_note=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.user_id, session.now, note],
        )?;
        let after = load_document(session, id)?.0;
        session.audit(
            "stock.request_rejected",
            "stock_document",
            Some(id),
            Some(&branch_id),
            Some(&note),
            Some(json!({"status": "pending"})),
            Some(json!({"status": "rejected", "number": after.number})),
        )?;
        Ok(after)
    })
}

/// Corrects a posted document with opposite movements. The original stays.
pub fn reverse_document(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<Document> {
    context::write(db, actor, "Reverse stock entry", |session| {
        let (document, branch_id, _) = load_document(session, id)?;
        session.require("stock.reverse", Scope::Branch(&branch_id))?;
        if document.status != "posted" {
            return Err(OpsError::conflict(
                "Only a posted entry can be reversed, and only once.",
            ));
        }
        let reason = text(reason, "reason", "Reason", 240)?;
        let location = location_ref(session, &document.location_id)?;
        reverse_movements(session, &location, "stock_document", id)?;
        session.connection().execute(
            "UPDATE stock_document SET status='reversed',reversed_by=?3,reversed_at=?4,reversal_reason=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.user_id, session.now, reason],
        )?;
        let after = load_document(session, id)?.0;
        session.audit(
            "stock.document_reversed",
            "stock_document",
            Some(id),
            Some(&branch_id),
            Some(&reason),
            Some(json!({"status": "posted"})),
            Some(document_json(&after)),
        )?;
        Ok(after)
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentFilter {
    pub status: Option<String>,
    pub location_id: Option<String>,
    pub limit: Option<u32>,
}

/// Documents without their lines, newest first.
pub fn list_documents(
    db: &Database,
    actor: &Actor,
    filter: &DocumentFilter,
) -> Result<Vec<Document>> {
    const VIEW: [&str; 2] = ["stock.view", "stock.adjust.approve"];
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    let status = filter.status.as_deref().filter(|v| !v.is_empty());
    let location = filter.location_id.as_deref().filter(|v| !v.is_empty());
    context::read(db, actor, |session| {
        let (all, branches) = session.branches_with(&VIEW);
        if !all && branches == "[]" {
            return Err(OpsError::denied("stock.view"));
        }
        let mut statement = session.connection().prepare(&format!(
            "{DOCUMENT_SELECT}
             WHERE d.business_id=?1 AND (?2 OR d.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR d.status=?4) AND (?5 IS NULL OR d.location_id=?5)
             ORDER BY d.rowid DESC LIMIT ?6"
        ))?;
        let rows = statement.query_map(
            params![
                session.business_id,
                all,
                branches,
                status,
                location,
                i64::from(limit)
            ],
            |row| Ok(document_row(session, row)?.0),
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn get_document(db: &Database, actor: &Actor, id: &str) -> Result<Document> {
    context::read(db, actor, |session| {
        let (document, branch_id, _) = load_document(session, id)?;
        if !session.allows("stock.adjust.approve", Scope::Branch(&branch_id)) {
            session.require("stock.view", Scope::Branch(&branch_id))?;
        }
        Ok(document)
    })
}
