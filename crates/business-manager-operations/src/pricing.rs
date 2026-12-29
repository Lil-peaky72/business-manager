//! Wholesale prices. A price belongs to one product unit, applies from a
//! minimum quantity, and covers a date range. The minimum of one base unit is
//! the default price; higher minimums are quantity breaks. Amounts are never
//! edited, so the history shows what applied when.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts;
use crate::context::{self, Scope, Session, new_id, text};
use crate::stock::{UnitRef, unit_ref};
use crate::{OpsError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriceInput {
    pub product_unit_id: String,
    /// In the chosen unit. Empty means the default price.
    pub min_quantity: Option<String>,
    pub unit_price: String,
    pub valid_from: String,
    pub valid_to: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Price {
    pub id: String,
    pub product_unit_id: String,
    pub unit_name: String,
    pub is_default: bool,
    pub min_quantity: String,
    pub unit_price: String,
    pub currency: String,
    pub valid_from: String,
    pub valid_to: Option<String>,
    /// `current`, `scheduled`, `ended`, `cancelled` or `retired_unit`.
    pub state: &'static str,
    pub created_by_name: String,
    pub created_at: String,
    pub cancel_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedPrice {
    pub price_id: String,
    pub unit_price: String,
    pub currency: String,
    pub unit_name: String,
    pub min_quantity: String,
    pub is_default: bool,
    pub date: String,
}

fn min_quantity_text(min_base: i64, num: i64, den: i64, scale: u32) -> String {
    if min_base == 1 {
        return "Any".to_owned();
    }
    amounts::from_base(min_base, num, den, scale)
        .unwrap_or_else(|| amounts::format_scaled(min_base, scale))
}

fn prices_where(session: &Session<'_>, condition: &str, id: &str) -> Result<Vec<Price>> {
    let sql = format!(
        "SELECT r.id,r.product_unit_id,u.name,r.min_qty_base,x.factor_num,x.factor_den,p.qty_scale,
                r.unit_price_minor,r.currency,r.valid_from,r.valid_to,r.status,x.is_active,
                COALESCE(a.display_name,'Unknown'),r.created_at,r.cancel_reason
         FROM price r
         JOIN product_unit x ON x.business_id=r.business_id AND x.id=r.product_unit_id
         JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
         JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
         LEFT JOIN app_user a ON a.business_id=r.business_id AND a.id=r.created_by
         WHERE r.business_id=?1 AND {condition}=?2
         ORDER BY x.is_base DESC, lower(u.name), r.min_qty_base, r.valid_from DESC, r.created_at DESC"
    );
    let mut statement = session.connection().prepare(&sql)?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let mut prices = Vec::new();
    while let Some(row) = rows.next()? {
        let min_base: i64 = row.get(3)?;
        let currency: String = row.get(8)?;
        let valid_from: String = row.get(9)?;
        let valid_to: Option<String> = row.get(10)?;
        let status: String = row.get(11)?;
        let unit_active: bool = row.get(12)?;
        let state = if status == "cancelled" {
            "cancelled"
        } else if valid_to
            .as_deref()
            .is_some_and(|end| end < session.today.as_str())
        {
            "ended"
        } else if !unit_active {
            "retired_unit"
        } else if valid_from > session.today {
            "scheduled"
        } else {
            "current"
        };
        prices.push(Price {
            id: row.get(0)?,
            product_unit_id: row.get(1)?,
            unit_name: row.get(2)?,
            is_default: min_base == 1,
            min_quantity: min_quantity_text(min_base, row.get(4)?, row.get(5)?, row.get(6)?),
            unit_price: amounts::format_money(row.get(7)?, &currency)?,
            currency,
            valid_from,
            valid_to,
            state,
            created_by_name: row.get(13)?,
            created_at: row.get(14)?,
            cancel_reason: row.get(15)?,
        });
    }
    Ok(prices)
}

fn price_json(price: &Price, unit: &UnitRef) -> serde_json::Value {
    json!({
        "sku": unit.sku, "unit": price.unit_name, "minimumQuantity": price.min_quantity,
        "unitPrice": format!("{} {}", price.currency, price.unit_price),
        "validFrom": price.valid_from, "validTo": price.valid_to,
    })
}

fn price_by_id(session: &Session<'_>, id: &str) -> Result<Price> {
    prices_where(session, "r.id", id)?
        .into_iter()
        .next()
        .ok_or(OpsError::NotFound("price"))
}

struct Existing {
    id: String,
    valid_from: String,
    valid_to: Option<String>,
    unit_price_minor: i64,
}

#[allow(clippy::too_many_arguments)]
fn insert_price(
    session: &Session<'_>,
    unit: &UnitRef,
    min_base: i64,
    minor: i64,
    from: &str,
    to: Option<&str>,
    reason: Option<&str>,
) -> Result<String> {
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO price(id,business_id,product_unit_id,min_qty_base,unit_price_minor,currency,
             valid_from,valid_to,created_by,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            id,
            session.business_id,
            unit.product_unit_id,
            min_base,
            minor,
            session.currency,
            from,
            to,
            session.user_id,
            session.now
        ],
    )?;
    let price = price_by_id(session, &id)?;
    session.audit(
        "price.created",
        "price",
        Some(&id),
        None,
        reason,
        None,
        Some(price_json(&price, unit)),
    )?;
    Ok(id)
}

pub fn list_prices(db: &Database, actor: &Actor, product_id: &str) -> Result<Vec<Price>> {
    context::read(db, actor, |session| {
        session.require("price.view", Scope::Any)?;
        prices_where(session, "x.product_id", product_id)
    })
}

/// Sets a price from a date. An earlier price for the same tier ends the day
/// before; with an end date, the earlier price resumes afterwards.
pub fn set_price(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &PriceInput,
) -> Result<Price> {
    context::write(db, actor, "Set price", |session| {
        session.require("price.update", Scope::Business)?;
        if let Some(id) = session.replay(request_id, input)? {
            return price_by_id(session, &id);
        }
        let unit = unit_ref(session, &input.product_unit_id)?;
        if !unit.product_active {
            return Err(OpsError::conflict(
                "Activate the product before pricing it.",
            ));
        }
        if !unit.for_sale {
            return Err(OpsError::invalid(
                "productUnitId",
                "This unit is not marked for selling.",
            ));
        }
        let minor = amounts::parse_money(&input.unit_price, &session.currency, "unitPrice")?;
        let min_base = match input
            .min_quantity
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            None => 1,
            Some(quantity) => {
                let base = amounts::to_base(
                    quantity,
                    unit.factor_num,
                    unit.factor_den,
                    unit.qty_scale,
                    "minQuantity",
                )?;
                if base <= 0 {
                    return Err(OpsError::invalid(
                        "minQuantity",
                        "Minimum quantity must be above zero.",
                    ));
                }
                base
            }
        };
        let from = input.valid_from.trim();
        session.check_date("validFrom", from)?;
        if from < session.today.as_str() {
            return Err(OpsError::invalid(
                "validFrom",
                "A price cannot start in the past.",
            ));
        }
        let to = input
            .valid_to
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if let Some(to) = to {
            session.check_date("validTo", to)?;
            if to < from {
                return Err(OpsError::invalid(
                    "validTo",
                    "The end date is before the start date.",
                ));
            }
        }

        let overlapping: Vec<Existing> = {
            let mut statement = session.connection().prepare(
                "SELECT id,valid_from,valid_to,unit_price_minor FROM price
                 WHERE business_id=?1 AND product_unit_id=?2 AND min_qty_base=?3 AND status='active'
                   AND valid_from<=COALESCE(?5,'9999-12-31') AND COALESCE(valid_to,'9999-12-31')>=?4
                 ORDER BY valid_from",
            )?;
            let rows = statement.query_map(
                params![
                    session.business_id,
                    unit.product_unit_id,
                    min_base,
                    from,
                    to
                ],
                |row| {
                    Ok(Existing {
                        id: row.get(0)?,
                        valid_from: row.get(1)?,
                        valid_to: row.get(2)?,
                        unit_price_minor: row.get(3)?,
                    })
                },
            )?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if let Some(later) = overlapping.iter().find(|e| e.valid_from.as_str() > from) {
            return Err(OpsError::conflict(format!(
                "A price is already scheduled from {}. Choose an end date before it, or remove it first.",
                later.valid_from
            )));
        }

        let mut resume = None;
        for existing in overlapping {
            let before = price_by_id(session, &existing.id)?;
            if existing.valid_from == from {
                session.connection().execute(
                    "UPDATE price SET status='cancelled',cancelled_by=?3,cancelled_at=?4,cancel_reason='Replaced'
                     WHERE business_id=?1 AND id=?2",
                    params![session.business_id, existing.id, session.user_id, session.now],
                )?;
                session.audit(
                    "price.cancelled",
                    "price",
                    Some(&existing.id),
                    None,
                    Some("Replaced"),
                    Some(price_json(&before, &unit)),
                    None,
                )?;
            } else {
                let end = session.day_before(from)?;
                session.connection().execute(
                    "UPDATE price SET valid_to=?3 WHERE business_id=?1 AND id=?2",
                    params![session.business_id, existing.id, end],
                )?;
                let after = price_by_id(session, &existing.id)?;
                session.audit(
                    "price.superseded",
                    "price",
                    Some(&existing.id),
                    None,
                    None,
                    Some(price_json(&before, &unit)),
                    Some(price_json(&after, &unit)),
                )?;
            }
            if let Some(to) = to
                && existing.valid_to.as_deref().is_none_or(|end| end > to)
            {
                resume = Some((
                    session.day_after(to)?,
                    existing.valid_to,
                    existing.unit_price_minor,
                ));
            }
        }

        let id = insert_price(session, &unit, min_base, minor, from, to, None)?;
        if let Some((resume_from, resume_to, resume_minor)) = resume {
            insert_price(
                session,
                &unit,
                min_base,
                resume_minor,
                &resume_from,
                resume_to.as_deref(),
                Some("Earlier price resumes"),
            )?;
        }
        session.remember(request_id, input, &id)?;
        price_by_id(session, &id)
    })
}

/// Removes a price without rewriting the past: one not yet in force before
/// today is cancelled, and one already running ends yesterday.
pub fn remove_price(
    db: &mut Database,
    actor: &Actor,
    price_id: &str,
    reason: &str,
) -> Result<Price> {
    context::write(db, actor, "Remove price", |session| {
        session.require("price.update", Scope::Business)?;
        let reason = text(reason, "reason", "Reason", 240)?;
        let (status, from, to, product_unit_id): (String, String, Option<String>, String) = session
            .connection()
            .query_row(
                "SELECT status,valid_from,valid_to,product_unit_id FROM price WHERE business_id=?1 AND id=?2",
                params![session.business_id, price_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or(OpsError::NotFound("price"))?;
        if status != "active"
            || to
                .as_deref()
                .is_some_and(|end| end < session.today.as_str())
        {
            return Err(OpsError::conflict(
                "Past and removed prices are history and cannot change.",
            ));
        }
        let before = price_by_id(session, price_id)?;
        let unit_name = before.unit_name.clone();
        let action = if from >= session.today {
            session.connection().execute(
                "UPDATE price SET status='cancelled',cancelled_by=?3,cancelled_at=?4,cancel_reason=?5
                 WHERE business_id=?1 AND id=?2",
                params![session.business_id, price_id, session.user_id, session.now, reason],
            )?;
            "price.cancelled"
        } else {
            let end = session.day_before(&session.today)?;
            session.connection().execute(
                "UPDATE price SET valid_to=?3 WHERE business_id=?1 AND id=?2",
                params![session.business_id, price_id, end],
            )?;
            "price.ended"
        };
        let after = price_by_id(session, price_id)?;
        session.audit(action, "price", Some(price_id), None, Some(&reason),
            Some(json!({"unit": unit_name, "unitPrice": before.unit_price, "validFrom": before.valid_from, "validTo": before.valid_to, "productUnitId": product_unit_id})),
            Some(json!({"state": after.state, "validTo": after.valid_to})))?;
        Ok(after)
    })
}

/// The set price as `(price id, unit price)`: the highest tier the quantity reaches.
pub(crate) fn price_on(
    session: &Session<'_>,
    product_unit_id: &str,
    qty_base: i64,
    date: &str,
) -> Result<Option<(String, i64)>> {
    Ok(session
        .connection()
        .query_row(
            "SELECT id,unit_price_minor FROM price
             WHERE business_id=?1 AND product_unit_id=?2 AND status='active' AND min_qty_base<=?3
               AND valid_from<=?4 AND COALESCE(valid_to,'9999-12-31')>=?4
             ORDER BY min_qty_base DESC LIMIT 1",
            params![session.business_id, product_unit_id, qty_base, date],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// The price for a quantity of a unit on a date, or `None` when there is none.
pub fn applicable_price(
    db: &Database,
    actor: &Actor,
    product_unit_id: &str,
    quantity: &str,
    date: Option<&str>,
) -> Result<Option<AppliedPrice>> {
    context::read(db, actor, |session| {
        session.require("price.view", Scope::Any)?;
        let unit = unit_ref(session, product_unit_id)?;
        let base = amounts::to_base(
            quantity,
            unit.factor_num,
            unit.factor_den,
            unit.qty_scale,
            "quantity",
        )?;
        let date = date
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .unwrap_or(&session.today);
        session.check_date("date", date)?;
        let found = price_on(session, product_unit_id, base, date)?;
        found
            .map(|(id, _)| {
                let price = price_by_id(session, &id)?;
                Ok(AppliedPrice {
                    price_id: price.id,
                    unit_price: price.unit_price,
                    currency: price.currency,
                    unit_name: price.unit_name,
                    min_quantity: price.min_quantity,
                    is_default: price.is_default,
                    date: date.to_owned(),
                })
            })
            .transpose()
    })
}
