//! Returned goods. The original sale never changes.
//!
//! A return's value first reduces what the sale still owes. Anything beyond that
//! was already paid for, so it is either refunded now or kept as customer credit.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, format_money, format_scaled};
use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::payments::{self, NewPayment, Payment, Source, Target, Tender};
use crate::stock::{self, next_number};
use crate::{OpsError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Disposition {
    /// Back into the location it was sold from.
    Restock,
    /// Credited to the customer, but never sellable stock again.
    Damaged,
}

impl Disposition {
    fn as_str(self) -> &'static str {
        match self {
            Self::Restock => "restock",
            Self::Damaged => "damaged",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReturnLineInput {
    pub sale_line_id: String,
    pub quantity: String,
    /// The quantity is in the base unit instead of the unit sold.
    #[serde(default)]
    pub in_base_units: bool,
    pub disposition: Disposition,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReturnInput {
    pub sale_id: String,
    pub reason: String,
    pub lines: Vec<ReturnLineInput>,
    /// Pay back whatever was already paid for. Leave out to keep it as credit.
    pub refund: Option<Tender>,
}

/// What posting a return would do.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnPreview {
    pub currency: String,
    pub total: String,
    /// Taken off what the sale still owes.
    pub reduces_debt: String,
    /// Already paid for: refund it or keep it as credit.
    pub refundable: String,
    /// A walk-in customer has no account to hold credit.
    pub must_refund: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnLine {
    pub sale_line_id: String,
    pub sku: String,
    pub product_name: String,
    pub quantity: String,
    pub base_unit: String,
    pub disposition: String,
    pub note: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleReturn {
    pub id: String,
    pub number: String,
    pub sale_id: String,
    pub sale_number: String,
    pub branch_id: String,
    pub customer_name: Option<String>,
    pub reason: String,
    pub currency: String,
    pub total: String,
    pub reduced_debt: String,
    pub business_date: String,
    pub created_by_name: String,
    pub lines: Vec<ReturnLine>,
    /// Paid back when the return was recorded.
    pub refund: Option<Payment>,
}

struct SaleRef {
    branch_id: String,
    location_id: String,
    customer_id: Option<String>,
    status: String,
}

fn sale_ref(session: &Session<'_>, id: &str) -> Result<SaleRef> {
    session
        .connection()
        .query_row(
            "SELECT branch_id,location_id,customer_id,status FROM sale WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| {
                Ok(SaleRef {
                    branch_id: row.get(0)?,
                    location_id: row.get(1)?,
                    customer_id: row.get(2)?,
                    status: row.get(3)?,
                })
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("sale"))
}

struct Prepared {
    sale_line_id: String,
    product_id: String,
    entered: String,
    qty_base: i64,
    value: i64,
    disposition: Disposition,
    note: String,
}

struct SoldLine {
    id: String,
    product_id: String,
    product_name: String,
    factor_num: i64,
    factor_den: i64,
    scale: u32,
    sold: i64,
    line_total: i64,
    returned: i64,
    credited: i64,
}

fn prepare(session: &Session<'_>, input: &ReturnInput) -> Result<Vec<Prepared>> {
    let mut sold: Vec<SoldLine> = {
        let mut statement = session.connection().prepare(
            "SELECT n.id,n.product_id,n.product_name,n.factor_num,n.factor_den,p.qty_scale,n.qty_base,n.line_total_minor,
                    COALESCE(sum(x.qty_base),0),COALESCE(sum(x.value_minor),0)
             FROM sale_line n JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
             LEFT JOIN sale_return_line x ON x.business_id=n.business_id AND x.sale_line_id=n.id
             WHERE n.business_id=?1 AND n.sale_id=?2 GROUP BY n.id",
        )?;
        let rows = statement.query_map(params![session.business_id, input.sale_id], |row| {
            Ok(SoldLine {
                id: row.get(0)?,
                product_id: row.get(1)?,
                product_name: row.get(2)?,
                factor_num: row.get(3)?,
                factor_den: row.get(4)?,
                scale: row.get(5)?,
                sold: row.get(6)?,
                line_total: row.get(7)?,
                returned: row.get(8)?,
                credited: row.get(9)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut prepared: Vec<Prepared> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let target = sold
            .iter_mut()
            .find(|s| s.id == line.sale_line_id)
            .ok_or(OpsError::NotFound("sale line"))?;
        if prepared
            .iter()
            .any(|p| p.sale_line_id == line.sale_line_id && p.disposition == line.disposition)
        {
            return Err(OpsError::invalid(
                "lines",
                format!("{} is listed twice.", target.product_name),
            ));
        }
        let (num, den) = if line.in_base_units {
            (1, 1)
        } else {
            (target.factor_num, target.factor_den)
        };
        let qty_base = amounts::to_base(&line.quantity, num, den, target.scale, "quantity")?;
        if qty_base == 0 {
            return Err(OpsError::invalid(
                "quantity",
                "Quantities must be above zero.",
            ));
        }
        if qty_base > target.sold - target.returned {
            return Err(OpsError::invalid(
                "quantity",
                format!(
                    "{}: only {} can still be returned.",
                    target.product_name,
                    format_scaled(target.sold - target.returned, target.scale)
                ),
            ));
        }
        target.returned += qty_base;
        let credited = amounts::share_of(target.line_total, target.returned, target.sold)?;
        let value = credited - target.credited;
        target.credited = credited;
        prepared.push(Prepared {
            sale_line_id: target.id.clone(),
            product_id: target.product_id.clone(),
            entered: line.quantity.trim().to_owned(),
            qty_base,
            value,
            disposition: line.disposition,
            note: optional_text(
                line.note.as_deref().unwrap_or_default(),
                "note",
                "Condition",
                240,
            )?,
        });
    }
    if prepared.is_empty() {
        return Err(OpsError::invalid(
            "lines",
            "Enter at least one returned quantity.",
        ));
    }
    Ok(prepared)
}

fn check(session: &Session<'_>, sale: &SaleRef) -> Result<()> {
    session.require("return.create", Scope::Branch(&sale.branch_id))?;
    if sale.status == "posted" {
        Ok(())
    } else {
        Err(OpsError::conflict("Only a completed sale can be returned."))
    }
}

pub fn preview_return(db: &Database, actor: &Actor, input: &ReturnInput) -> Result<ReturnPreview> {
    context::read(db, actor, |session| {
        let sale = sale_ref(session, &input.sale_id)?;
        check(session, &sale)?;
        let total: i64 = prepare(session, input)?.iter().map(|l| l.value).sum();
        let settles = total.min(payments::outstanding(session, &input.sale_id)?);
        let money = |minor| format_money(minor, &session.currency);
        Ok(ReturnPreview {
            currency: session.currency.clone(),
            total: money(total)?,
            reduces_debt: money(settles)?,
            refundable: money(total - settles)?,
            must_refund: sale.customer_id.is_none() && total > settles,
        })
    })
}

pub fn post_return(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &ReturnInput,
) -> Result<SaleReturn> {
    context::write(db, actor, "Record return", |session| {
        let sale = sale_ref(session, &input.sale_id)?;
        check(session, &sale)?;
        if input.refund.is_some() {
            session.require("refund.issue", Scope::Branch(&sale.branch_id))?;
        }
        if let Some(id) = session.replay(request_id, input)? {
            return load(session, &id);
        }
        let reason = text(&input.reason, "reason", "Reason", 240)?;
        let lines = prepare(session, input)?;
        let total: i64 = lines.iter().map(|l| l.value).sum();
        let settles = total.min(payments::outstanding(session, &input.sale_id)?);
        let paid_for = total - settles;
        if input.refund.is_some() && paid_for == 0 {
            return Err(OpsError::invalid(
                "refund",
                "Nothing is due back: the return only reduces what the customer owes.",
            ));
        }
        if input.refund.is_none() && paid_for > 0 && sale.customer_id.is_none() {
            return Err(OpsError::invalid(
                "refund",
                "A walk-in customer has no account for credit. Choose how to refund them.",
            ));
        }

        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO sale_return(id,business_id,branch_id,device_id,sale_id,doc_number,reason,total_minor,
                 created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                id,
                session.business_id,
                sale.branch_id,
                session.device_id,
                input.sale_id,
                next_number(session, "sale_return", "1=1", "RTN")?,
                reason,
                total,
                session.user_id,
                session.now,
                session.today
            ],
        )?;
        for line in &lines {
            let line_id = new_id()?;
            session.connection().execute(
                "INSERT INTO sale_return_line(id,business_id,return_id,sale_line_id,entered_qty,qty_base,disposition,note,value_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    line_id,
                    session.business_id,
                    id,
                    line.sale_line_id,
                    line.entered,
                    line.qty_base,
                    line.disposition.as_str(),
                    line.note,
                    line.value
                ],
            )?;
            if line.disposition == Disposition::Restock {
                stock::post_sale_return(
                    session,
                    &sale.location_id,
                    &line.product_id,
                    line.qty_base,
                    &id,
                    &line_id,
                )?;
            }
        }

        let mut refund_id = None;
        if total > 0 {
            let credit_id = new_id()?;
            session.connection().execute(
                "INSERT INTO customer_credit(id,business_id,branch_id,customer_id,sale_return_id,amount_minor,created_at,business_date)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    credit_id,
                    session.business_id,
                    sale.branch_id,
                    sale.customer_id,
                    id,
                    total,
                    session.now,
                    session.today
                ],
            )?;
            if settles > 0 {
                payments::allocate(
                    session,
                    Source::Credit(&credit_id),
                    Target::Sale(&input.sale_id),
                    settles,
                )?;
            }
            if let Some(tender) = &input.refund {
                let refund = payments::insert_payment(
                    session,
                    &NewPayment {
                        branch_id: &sale.branch_id,
                        customer_id: sale.customer_id.as_deref(),
                        incoming: false,
                        tender,
                        amount: paid_for,
                        note: &reason,
                        sale_return_id: Some(&id),
                    },
                )?;
                payments::allocate(
                    session,
                    Source::Credit(&credit_id),
                    Target::Refund(&refund),
                    paid_for,
                )?;
                refund_id = Some(refund);
            }
        }

        let done = load(session, &id)?;
        session.audit(
            "return.posted",
            "sale_return",
            Some(&id),
            Some(&sale.branch_id),
            Some(&reason),
            None,
            Some(return_json(&done)),
        )?;
        if let (Some(refund_id), Some(refund)) = (refund_id, &done.refund) {
            session.audit(
                "payment.refunded",
                "payment",
                Some(&refund_id),
                Some(&sale.branch_id),
                Some(&reason),
                None,
                Some(payments::payment_json(refund)),
            )?;
        }
        session.remember(request_id, input, &id)?;
        Ok(done)
    })
}

fn return_json(done: &SaleReturn) -> serde_json::Value {
    json!({
        "number": done.number, "sale": done.sale_number, "customer": done.customer_name,
        "total": format!("{} {}", done.currency, done.total), "reducedDebt": done.reduced_debt,
        "refunded": done.refund.as_ref().map(|r| &r.amount),
        "lines": done.lines.iter().map(|l| json!({
            "sku": l.sku, "quantity": format!("{} {}", l.quantity, l.base_unit),
            "disposition": l.disposition, "value": l.value, "note": l.note,
        })).collect::<Vec<_>>(),
    })
}

fn load(session: &Session<'_>, id: &str) -> Result<SaleReturn> {
    let (mut done, total, reduced, refund_id) = session
        .connection()
        .query_row(
            "SELECT r.id,r.doc_number,r.sale_id,s.doc_number,r.branch_id,NULLIF(s.customer_name,''),r.reason,s.currency,
                    r.business_date,COALESCE(u.display_name,'Unknown'),r.total_minor,
                    COALESCE((SELECT sum(a.amount_minor) FROM allocation a
                              JOIN customer_credit c ON c.business_id=a.business_id AND c.id=a.credit_id
                              WHERE c.business_id=r.business_id AND c.sale_return_id=r.id AND a.sale_id=r.sale_id
                                AND a.created_at=r.created_at),0),
                    (SELECT p.id FROM payment p WHERE p.business_id=r.business_id AND p.sale_return_id=r.id)
             FROM sale_return r JOIN sale s ON s.business_id=r.business_id AND s.id=r.sale_id
             LEFT JOIN app_user u ON u.business_id=r.business_id AND u.id=r.created_by
             WHERE r.business_id=?1 AND r.id=?2",
            params![session.business_id, id],
            |row| {
                Ok((
                    SaleReturn {
                        id: row.get(0)?,
                        number: row.get(1)?,
                        sale_id: row.get(2)?,
                        sale_number: row.get(3)?,
                        branch_id: row.get(4)?,
                        customer_name: row.get(5)?,
                        reason: row.get(6)?,
                        currency: row.get(7)?,
                        business_date: row.get(8)?,
                        created_by_name: row.get(9)?,
                        total: String::new(),
                        reduced_debt: String::new(),
                        lines: Vec::new(),
                        refund: None,
                    },
                    row.get::<_, i64>(10)?,
                    row.get::<_, i64>(11)?,
                    row.get::<_, Option<String>>(12)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("return"))?;
    done.total = format_money(total, &done.currency)?;
    done.reduced_debt = format_money(reduced, &done.currency)?;
    done.refund = refund_id.map(|p| payments::load(session, &p)).transpose()?;
    let mut statement = session.connection().prepare(
        "SELECT x.sale_line_id,n.sku,n.product_name,x.qty_base,p.qty_scale,u.symbol,x.disposition,x.note,x.value_minor
         FROM sale_return_line x
         JOIN sale_line n ON n.business_id=x.business_id AND n.id=x.sale_line_id
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE x.business_id=?1 AND x.return_id=?2 ORDER BY x.rowid",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        done.lines.push(ReturnLine {
            sale_line_id: row.get(0)?,
            sku: row.get(1)?,
            product_name: row.get(2)?,
            quantity: format_scaled(row.get(3)?, row.get(4)?),
            base_unit: row.get(5)?,
            disposition: row.get(6)?,
            note: row.get(7)?,
            value: format_money(row.get(8)?, &done.currency)?,
        });
    }
    Ok(done)
}

pub fn get_return(db: &Database, actor: &Actor, id: &str) -> Result<SaleReturn> {
    context::read(db, actor, |session| {
        let done = load(session, id)?;
        if !session.allows("return.create", Scope::Branch(&done.branch_id)) {
            session.require("sale.view", Scope::Branch(&done.branch_id))?;
        }
        Ok(done)
    })
}
