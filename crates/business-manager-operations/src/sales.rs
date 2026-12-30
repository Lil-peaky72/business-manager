//! Wholesale sales: quoting, drafts, posting and history.
//!
//! Posting is one transaction: it re-prices, numbers and freezes the sale,
//! issues the stock through the ledger and records any payment. If one part
//! fails nothing is kept. There is no tax calculation (D-02 is open).

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, MAX_MONEY_MINOR, format_money, format_scaled, parse_money};
use crate::context::{self, Scope, Session, new_id, optional_text};
use crate::payments::{self, NewPayment, Source, Target, Tender};
use crate::pricing::price_on;
use crate::stock::{self, LocationRef, UnitRef, location_ref, next_number, unit_ref};
use crate::{OpsError, Result};

const MAX_LINES: usize = 200;
const VIEW: [&str; 3] = ["sale.view", "sale.create", "sale.post"];
const OVERRIDE: &str = "sale.discount.override";

// Input ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaleLineInput {
    pub product_unit_id: String,
    /// In the chosen unit.
    pub quantity: String,
    /// Leave out to use the set price for this quantity.
    pub unit_price: Option<String>,
    /// An amount off the whole line.
    pub discount: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaleInput {
    /// Where the stock comes from. It also decides the branch.
    pub location_id: String,
    /// `None` is a walk-in customer, who must pay in full.
    pub customer_id: Option<String>,
    pub note: Option<String>,
    pub lines: Vec<SaleLineInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftRef {
    pub id: String,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SalePayment {
    pub amount: String,
    pub tender: Tender,
}

/// Exactly one of `draft` and `sale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostSaleInput {
    pub draft: Option<DraftRef>,
    pub sale: Option<SaleInput>,
    /// The total the customer was shown. Posting stops if prices moved since.
    pub expected_total: String,
    /// Credit the customer already holds, used before the payment.
    pub use_credit: Option<String>,
    /// Leave out for a sale entirely on credit.
    pub payment: Option<SalePayment>,
}

// Output -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteLine {
    pub product_unit_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub quantity: String,
    /// The set price, when there is one.
    pub list_price: Option<String>,
    pub unit_price: String,
    pub discount: String,
    pub total: String,
    pub is_override: bool,
    /// On hand at the location, in the base unit.
    pub available: String,
    pub base_unit: String,
    /// Whether the location can supply the whole sale's need for this product.
    pub enough_stock: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub currency: String,
    pub subtotal: String,
    pub discount: String,
    pub total: String,
    pub lines: Vec<QuoteLine>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleLine {
    pub id: String,
    pub product_id: String,
    pub product_unit_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit_name: String,
    pub quantity: String,
    pub list_price: Option<String>,
    pub unit_price: String,
    pub discount: String,
    pub total: String,
    pub is_override: bool,
    pub override_by_name: Option<String>,
    pub base_unit: String,
    /// In the base unit.
    pub base_quantity: String,
    pub returned: String,
    pub returnable: String,
    /// Still returnable in the sold unit, when that is exact.
    pub returnable_in_unit: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleReturnSummary {
    pub id: String,
    pub number: String,
    pub business_date: String,
    pub total: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleSummary {
    pub id: String,
    /// `None` until posted.
    pub number: Option<String>,
    /// `draft`, `posted` or `discarded`.
    pub status: String,
    pub version: i64,
    pub branch_id: String,
    pub branch_name: String,
    pub location_id: String,
    pub location_name: String,
    pub customer_id: Option<String>,
    /// As it was when the sale was posted.
    pub customer_name: Option<String>,
    pub business_date: String,
    pub created_by_name: String,
    pub posted_by_name: Option<String>,
    pub currency: String,
    pub total: String,
    pub returned: String,
    pub outstanding: String,
    /// `unpaid`, `part_paid` or `paid`; `None` for drafts.
    pub payment_state: Option<&'static str>,
    /// `none`, `partial` or `full`.
    pub return_state: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sale {
    #[serde(flatten)]
    pub summary: SaleSummary,
    pub note: String,
    /// UTC.
    pub posted_at: Option<String>,
    pub subtotal: String,
    pub discount: String,
    pub lines: Vec<SaleLine>,
    /// Payments used on this sale and refunds of its returns.
    pub payments: Vec<payments::Payment>,
    pub returns: Vec<SaleReturnSummary>,
    pub can_edit: bool,
    pub can_post: bool,
    pub can_receive_payment: bool,
    pub can_return: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalePage {
    pub items: Vec<SaleSummary>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaleFilter {
    /// Sale number or customer name.
    pub search: Option<String>,
    pub status: Option<String>,
    pub customer_id: Option<String>,
    pub location_id: Option<String>,
    #[serde(default)]
    pub unpaid_only: bool,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

// Pricing a cart -----------------------------------------------------------------

struct Priced {
    unit: UnitRef,
    entered: String,
    qty_base: i64,
    price_id: Option<String>,
    list_price: Option<i64>,
    unit_price: i64,
    gross: i64,
    discount: i64,
    override_by: Option<String>,
}

impl Priced {
    fn total(&self) -> i64 {
        self.gross - self.discount
    }
}

/// A price or discount already approved on a saved draft line.
struct Approved {
    product_unit_id: String,
    qty_base: i64,
    unit_price: i64,
    discount: i64,
    by: String,
}

struct Totals {
    subtotal: i64,
    discount: i64,
}

impl Totals {
    fn total(&self) -> i64 {
        self.subtotal - self.discount
    }
}

fn price_lines(
    session: &Session<'_>,
    lines: &[SaleLineInput],
    branch_id: &str,
    approved: &[Approved],
) -> Result<(Vec<Priced>, Totals)> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
    }
    let mut priced: Vec<Priced> = Vec::with_capacity(lines.len());
    let (mut subtotal, mut discounts) = (0_i64, 0_i64);
    for line in lines {
        let unit = unit_ref(session, &line.product_unit_id)?;
        if !unit.product_active {
            return Err(OpsError::conflict(format!(
                "{} is inactive.",
                unit.product_name
            )));
        }
        if !unit.for_sale {
            return Err(OpsError::invalid(
                "productUnitId",
                format!("{} is not sold in {}.", unit.product_name, unit.unit_name),
            ));
        }
        // Splitting one unit over two lines would hide a quantity price.
        if priced
            .iter()
            .any(|p| p.unit.product_unit_id == unit.product_unit_id)
        {
            return Err(OpsError::invalid(
                "lines",
                format!(
                    "{} ({}) is listed twice.",
                    unit.product_name, unit.unit_name
                ),
            ));
        }
        let qty_base = amounts::to_base(
            &line.quantity,
            unit.factor_num,
            unit.factor_den,
            unit.qty_scale,
            "quantity",
        )?;
        if qty_base == 0 {
            return Err(OpsError::invalid(
                "quantity",
                "Quantities must be above zero.",
            ));
        }
        let given = |value: &Option<String>, field| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| parse_money(v, &session.currency, field))
                .transpose()
        };
        let list = price_on(session, &unit.product_unit_id, qty_base, &session.today)?;
        let list_price = list.as_ref().map(|l| l.1);
        let unit_price = match (given(&line.unit_price, "unitPrice")?, list_price) {
            (Some(price), _) | (None, Some(price)) => price,
            (None, None) => {
                return Err(OpsError::invalid(
                    "unitPrice",
                    format!(
                        "{} has no price per {} today.",
                        unit.product_name, unit.unit_name
                    ),
                ));
            }
        };
        let gross = amounts::line_amount(
            unit_price,
            qty_base,
            unit.factor_num,
            unit.factor_den,
            unit.qty_scale,
        )?;
        let discount = given(&line.discount, "discount")?.unwrap_or(0);
        if discount > gross {
            return Err(OpsError::invalid(
                "discount",
                "A discount cannot exceed the line amount.",
            ));
        }
        let override_by = if discount == 0 && Some(unit_price) == list_price {
            None
        } else if session.allows(OVERRIDE, Scope::Branch(branch_id)) {
            // Whoever holds the permission takes responsibility unless it was already approved.
            Some(
                approved_by(
                    approved,
                    &unit.product_unit_id,
                    qty_base,
                    unit_price,
                    discount,
                )
                .unwrap_or(&session.user_id)
                .to_owned(),
            )
        } else if let Some(by) = approved_by(
            approved,
            &unit.product_unit_id,
            qty_base,
            unit_price,
            discount,
        ) {
            Some(by.to_owned())
        } else {
            return Err(OpsError::Denied {
                permission: OVERRIDE.to_owned(),
                message: format!(
                    "You cannot change the price of {} or discount it.",
                    unit.product_name
                ),
            });
        };
        subtotal = subtotal
            .checked_add(gross)
            .filter(|v| *v <= MAX_MONEY_MINOR)
            .ok_or_else(|| OpsError::invalid("lines", "The sale total is too large."))?;
        discounts += discount;
        priced.push(Priced {
            entered: line.quantity.trim().to_owned(),
            qty_base,
            price_id: list.map(|l| l.0),
            list_price,
            unit_price,
            gross,
            discount,
            override_by,
            unit,
        });
    }
    Ok((
        priced,
        Totals {
            subtotal,
            discount: discounts,
        },
    ))
}

fn approved_by<'a>(
    approved: &'a [Approved],
    product_unit_id: &str,
    qty_base: i64,
    unit_price: i64,
    discount: i64,
) -> Option<&'a str> {
    approved
        .iter()
        .find(|a| {
            a.product_unit_id == product_unit_id
                && a.qty_base == qty_base
                && a.unit_price == unit_price
                && a.discount == discount
        })
        .map(|a| a.by.as_str())
}

/// Checks a cart and prices it without saving anything.
pub fn quote_sale(db: &Database, actor: &Actor, input: &SaleInput) -> Result<Quote> {
    quote_draft(db, actor, None, input)
}

/// The same for a draft being edited: prices already approved on it still stand.
pub fn quote_draft(
    db: &Database,
    actor: &Actor,
    draft: Option<&str>,
    input: &SaleInput,
) -> Result<Quote> {
    context::read(db, actor, |session| {
        let location = location_ref(session, &input.location_id)?;
        session.require("sale.create", Scope::Branch(&location.branch_id))?;
        location.require_active()?;
        let stored = draft.map(|id| stored_draft(session, id)).transpose()?;
        if let Some(stored) = &stored {
            session.require("sale.create", Scope::Branch(&stored.branch_id))?;
        }
        let approved = stored.as_ref().map_or(&[][..], |s| &s.approved);
        let (lines, totals) = price_lines(session, &input.lines, &location.branch_id, approved)?;
        let money = |minor| format_money(minor, &session.currency);
        let mut quoted = Vec::with_capacity(lines.len());
        for line in &lines {
            let available = stock::on_hand(session, &location.id, &line.unit.product_id)?;
            let needed: i128 = lines
                .iter()
                .filter(|l| l.unit.product_id == line.unit.product_id)
                .map(|l| i128::from(l.qty_base))
                .sum();
            quoted.push(QuoteLine {
                product_unit_id: line.unit.product_unit_id.clone(),
                sku: line.unit.sku.clone(),
                product_name: line.unit.product_name.clone(),
                unit_name: line.unit.unit_name.clone(),
                quantity: line.entered.clone(),
                list_price: line.list_price.map(money).transpose()?,
                unit_price: money(line.unit_price)?,
                discount: money(line.discount)?,
                total: money(line.total())?,
                is_override: line.override_by.is_some(),
                available: format_scaled(available, line.unit.qty_scale),
                base_unit: base_symbol(session, &line.unit.product_id)?,
                enough_stock: needed <= i128::from(available),
            });
        }
        Ok(Quote {
            currency: session.currency.clone(),
            subtotal: money(totals.subtotal)?,
            discount: money(totals.discount)?,
            total: money(totals.total())?,
            lines: quoted,
        })
    })
}

fn base_symbol(session: &Session<'_>, product_id: &str) -> Result<String> {
    Ok(session.connection().query_row(
        "SELECT u.symbol FROM product p JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE p.business_id=?1 AND p.id=?2",
        params![session.business_id, product_id],
        |row| row.get(0),
    )?)
}

// Drafts ---------------------------------------------------------------------------

struct Stored {
    status: String,
    version: i64,
    branch_id: String,
    input: SaleInput,
    approved: Vec<Approved>,
}

/// A saved draft as an input: only approved prices and discounts are fixed, and
/// everything else is priced again.
fn stored_draft(session: &Session<'_>, id: &str) -> Result<Stored> {
    let (status, version, branch_id, location_id, customer_id, note) = session
        .connection()
        .query_row(
            "SELECT status,version,branch_id,location_id,customer_id,note FROM sale WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("sale"))?;
    let (mut lines, mut approved) = (Vec::new(), Vec::new());
    let mut statement = session.connection().prepare(
        "SELECT product_unit_id,entered_qty,qty_base,unit_price_minor,discount_minor,override_by
         FROM sale_line WHERE business_id=?1 AND sale_id=?2 ORDER BY line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let product_unit_id: String = row.get(0)?;
        let (unit_price, discount): (i64, i64) = (row.get(3)?, row.get(4)?);
        let by: Option<String> = row.get(5)?;
        let fixed = |minor| format_money(minor, &session.currency);
        lines.push(SaleLineInput {
            product_unit_id: product_unit_id.clone(),
            quantity: row.get(1)?,
            unit_price: by.is_some().then(|| fixed(unit_price)).transpose()?,
            discount: (discount > 0).then(|| fixed(discount)).transpose()?,
        });
        if let Some(by) = by {
            approved.push(Approved {
                product_unit_id,
                qty_base: row.get(2)?,
                unit_price,
                discount,
                by,
            });
        }
    }
    Ok(Stored {
        status,
        version,
        branch_id,
        input: SaleInput {
            location_id,
            customer_id,
            note: Some(note),
            lines,
        },
        approved,
    })
}

fn open_draft(session: &Session<'_>, draft: &DraftRef) -> Result<Stored> {
    let stored = stored_draft(session, &draft.id)?;
    if stored.status != "draft" {
        return Err(OpsError::conflict("This sale is already closed."));
    }
    if stored.version != draft.version {
        return Err(OpsError::conflict(
            "This draft changed since you opened it. Reload and try again.",
        ));
    }
    Ok(stored)
}

/// Name of a customer who may buy.
fn buying_customer(session: &Session<'_>, id: Option<&str>) -> Result<String> {
    let Some(id) = id else {
        return Ok(String::new());
    };
    let found: Option<(String, bool)> = session
        .connection()
        .query_row(
            "SELECT name,is_active FROM customer WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match found {
        None => Err(OpsError::NotFound("customer")),
        Some((name, false)) => Err(OpsError::conflict(format!("{name} is inactive."))),
        Some((name, true)) => Ok(name),
    }
}

/// Writes the header and lines of a draft, new or existing.
fn write_draft(
    session: &Session<'_>,
    existing: Option<&str>,
    location: &LocationRef,
    input: &SaleInput,
    lines: &[Priced],
    totals: &Totals,
) -> Result<String> {
    let customer_id = input.customer_id.as_deref().filter(|c| !c.is_empty());
    let customer_name = buying_customer(session, customer_id)?;
    let note = optional_text(
        input.note.as_deref().unwrap_or_default(),
        "note",
        "Note",
        500,
    )?;
    let id = match existing {
        Some(id) => {
            session.connection().execute(
                "DELETE FROM sale_line WHERE business_id=?1 AND sale_id=?2",
                params![session.business_id, id],
            )?;
            session.connection().execute(
                "UPDATE sale SET branch_id=?3,location_id=?4,customer_id=?5,customer_name=?6,note=?7,subtotal_minor=?8,
                     discount_minor=?9,total_minor=?10,version=version+1,updated_at=?11,business_date=?12
                 WHERE business_id=?1 AND id=?2",
                params![
                    session.business_id, id, location.branch_id, location.id, customer_id, customer_name, note,
                    totals.subtotal, totals.discount, totals.total(), session.now, session.today
                ],
            )?;
            id.to_owned()
        }
        None => {
            let id = new_id()?;
            session.connection().execute(
                "INSERT INTO sale(id,business_id,branch_id,location_id,device_id,customer_id,customer_name,note,currency,
                     subtotal_minor,discount_minor,total_minor,created_by,created_at,updated_at,business_date)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14,?15)",
                params![
                    id, session.business_id, location.branch_id, location.id, session.device_id, customer_id,
                    customer_name, note, session.currency, totals.subtotal, totals.discount, totals.total(),
                    session.user_id, session.now, session.today
                ],
            )?;
            id
        }
    };
    for (index, line) in lines.iter().enumerate() {
        session.connection().execute(
            "INSERT INTO sale_line(id,business_id,sale_id,line_no,product_id,product_unit_id,sku,product_name,unit_name,
                 factor_num,factor_den,entered_qty,qty_base,price_id,list_price_minor,unit_price_minor,gross_minor,
                 discount_minor,line_total_minor,override_by)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![
                new_id()?, session.business_id, id, index as i64 + 1, line.unit.product_id, line.unit.product_unit_id,
                line.unit.sku, line.unit.product_name, line.unit.unit_name, line.unit.factor_num, line.unit.factor_den,
                line.entered, line.qty_base, line.price_id, line.list_price, line.unit_price, line.gross, line.discount,
                line.total(), line.override_by
            ],
        )?;
    }
    Ok(id)
}

fn sale_json(sale: &Sale) -> serde_json::Value {
    let s = &sale.summary;
    json!({
        "number": s.number, "location": s.location_name, "customer": s.customer_name,
        "total": format!("{} {}", s.currency, s.total), "discount": sale.discount, "outstanding": s.outstanding,
        "lines": sale.lines.iter().map(|l| json!({
            "sku": l.sku, "quantity": format!("{} {}", l.quantity, l.unit_name), "setPrice": l.list_price,
            "price": l.unit_price, "discount": l.discount, "total": l.total, "priceApprovedBy": l.override_by_name,
        })).collect::<Vec<_>>(),
    })
}

/// Creates a draft, or replaces the contents of one. A draft holds no stock.
pub fn save_draft(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    draft: Option<&DraftRef>,
    input: &SaleInput,
) -> Result<Sale> {
    let operation = if draft.is_some() {
        "Edit sale draft"
    } else {
        "Create sale draft"
    };
    context::write(db, actor, operation, |session| {
        let location = location_ref(session, &input.location_id)?;
        session.require("sale.create", Scope::Branch(&location.branch_id))?;
        let payload = (draft, input);
        if let Some(id) = session.replay(request_id, &payload)? {
            return load(session, &id);
        }
        let stored = draft.map(|d| open_draft(session, d)).transpose()?;
        if let Some(stored) = &stored {
            session.require("sale.create", Scope::Branch(&stored.branch_id))?;
        }
        location.require_active()?;
        let approved = stored.as_ref().map_or(&[][..], |s| &s.approved);
        let (lines, totals) = price_lines(session, &input.lines, &location.branch_id, approved)?;
        let before = draft.map(|d| load(session, &d.id)).transpose()?;
        let id = write_draft(
            session,
            draft.map(|d| d.id.as_str()),
            &location,
            input,
            &lines,
            &totals,
        )?;
        let sale = load(session, &id)?;
        let action = if before.is_some() {
            "sale.draft_updated"
        } else {
            "sale.draft_created"
        };
        session.audit(
            action,
            "sale",
            Some(&id),
            Some(&location.branch_id),
            None,
            before.as_ref().map(sale_json),
            Some(sale_json(&sale)),
        )?;
        session.remember(request_id, &payload, &id)?;
        Ok(sale)
    })
}

pub fn discard_draft(db: &mut Database, actor: &Actor, draft: &DraftRef) -> Result<Sale> {
    context::write(db, actor, "Discard sale draft", |session| {
        let branch_id = stored_draft(session, &draft.id)?.branch_id;
        session.require("sale.create", Scope::Branch(&branch_id))?;
        open_draft(session, draft)?;
        session.connection().execute(
            "UPDATE sale SET status='discarded',closed_by=?3,closed_at=?4,updated_at=?4,version=version+1
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, draft.id, session.user_id, session.now],
        )?;
        session.audit(
            "sale.draft_discarded",
            "sale",
            Some(&draft.id),
            Some(&branch_id),
            None,
            Some(json!({"status": "draft"})),
            Some(json!({"status": "discarded"})),
        )?;
        load(session, &draft.id)
    })
}

// Posting ----------------------------------------------------------------------------

/// What the whole business is owed by the customer, less credit they hold. Used
/// for the limit even when the user may see only one branch.
fn check_credit(session: &Session<'_>, customer_id: &str, name: &str) -> Result<()> {
    let (allowed, limit, balance): (bool, Option<i64>, i64) = session.connection().query_row(
        "SELECT credit_allowed,credit_limit_minor,
           COALESCE((SELECT sum(outstanding_minor) FROM customer_debt WHERE business_id=?1 AND customer_id=?2),0)
           -COALESCE((SELECT sum(available_minor) FROM customer_credit_balance WHERE business_id=?1 AND customer_id=?2),0)
         FROM customer WHERE business_id=?1 AND id=?2",
        params![session.business_id, customer_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if !allowed {
        return Err(OpsError::conflict(format!(
            "{name} is not allowed to buy on credit. Take full payment."
        )));
    }
    if limit.is_some_and(|limit| balance > limit) {
        return Err(OpsError::conflict(format!(
            "This sale would take {name} over their credit limit."
        )));
    }
    Ok(())
}

pub fn post_sale(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &PostSaleInput,
) -> Result<Sale> {
    context::write(db, actor, "Complete sale", |session| {
        // Work out the branch first: permission comes before anything else.
        let stored = match (&input.draft, &input.sale) {
            (Some(draft), None) => Some(stored_draft(session, &draft.id)?),
            (None, Some(_)) => None,
            _ => {
                return Err(OpsError::invalid(
                    "sale",
                    "Post either a draft or a new sale.",
                ));
            }
        };
        let cart = match (&stored, &input.sale) {
            (Some(stored), _) => &stored.input,
            (None, Some(sale)) => sale,
            (None, None) => return Err(OpsError::NotFound("sale")),
        };
        let location = location_ref(session, &cart.location_id)?;
        let branch = Scope::Branch(&location.branch_id);
        session.require("sale.post", branch)?;
        if stored.is_none() {
            session.require("sale.create", branch)?;
        }
        if input.payment.is_some() {
            session.require("payment.receive", branch)?;
        }
        if input.use_credit.is_some() {
            session.require("payment.allocate", branch)?;
        }
        if let Some(id) = session.replay(request_id, input)? {
            return load(session, &id);
        }
        if let Some(draft) = &input.draft {
            open_draft(session, draft)?;
        }
        location.require_active()?;

        let approved = stored.as_ref().map_or(&[][..], |s| &s.approved);
        let (lines, totals) = price_lines(session, &cart.lines, &location.branch_id, approved)?;
        let money = |minor| format_money(minor, &session.currency);
        if parse_money(&input.expected_total, &session.currency, "expectedTotal")? != totals.total()
        {
            return Err(OpsError::conflict(format!(
                "Prices have changed. The total is now {} {}. Check it with the customer and try again.",
                session.currency,
                money(totals.total())?
            )));
        }

        let id = write_draft(
            session,
            input.draft.as_ref().map(|d| d.id.as_str()),
            &location,
            cart,
            &lines,
            &totals,
        )?;
        let number = next_number(session, "sale", "status='posted'", "SAL")?;
        session.connection().execute(
            "UPDATE sale SET status='posted',doc_number=?3,closed_by=?4,closed_at=?5,updated_at=?5
             WHERE business_id=?1 AND id=?2",
            params![
                session.business_id,
                id,
                number,
                session.user_id,
                session.now
            ],
        )?;

        let issued: Vec<(String, String, i64)> = {
            let mut statement = session.connection().prepare(
                "SELECT id,product_id,qty_base FROM sale_line WHERE business_id=?1 AND sale_id=?2 ORDER BY line_no",
            )?;
            let rows = statement.query_map(params![session.business_id, id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (line_id, product_id, qty_base) in &issued {
            stock::post_sale_issue(session, &location.id, product_id, *qty_base, &id, line_id)?;
        }

        let customer_id = cart.customer_id.as_deref().filter(|c| !c.is_empty());
        if let Some(credit) = &input.use_credit {
            let amount = parse_money(credit, &session.currency, "useCredit")?;
            let customer = customer_id.ok_or_else(|| {
                OpsError::invalid("useCredit", "A walk-in customer has no credit.")
            })?;
            if amount > totals.total() {
                return Err(OpsError::invalid(
                    "useCredit",
                    "That is more than the sale total.",
                ));
            }
            payments::use_credit(
                session,
                customer,
                &location.branch_id,
                Target::Sale(&id),
                amount,
            )?;
        }
        let mut payment_id = None;
        if let Some(payment) = &input.payment {
            let amount = parse_money(&payment.amount, &session.currency, "amount")?;
            let owed = payments::outstanding(session, &id)?;
            if amount > owed {
                return Err(OpsError::invalid(
                    "amount",
                    format!(
                        "Only {} {} is due. Record the amount kept, not the cash handed over.",
                        session.currency,
                        money(owed)?
                    ),
                ));
            }
            let paid = payments::insert_payment(
                session,
                &NewPayment {
                    branch_id: &location.branch_id,
                    customer_id,
                    incoming: true,
                    tender: &payment.tender,
                    amount,
                    note: "",
                    sale_return_id: None,
                },
            )?;
            payments::allocate(session, Source::Payment(&paid), Target::Sale(&id), amount)?;
            payment_id = Some(paid);
        }
        let sale = load(session, &id)?;
        if payments::outstanding(session, &id)? > 0 {
            match customer_id {
                None => {
                    return Err(OpsError::invalid(
                        "amount",
                        "A walk-in customer must pay in full. Choose a customer to sell on credit.",
                    ));
                }
                Some(customer) => {
                    check_credit(
                        session,
                        customer,
                        sale.summary.customer_name.as_deref().unwrap_or_default(),
                    )?;
                }
            }
        }

        session.audit(
            "sale.posted",
            "sale",
            Some(&id),
            Some(&location.branch_id),
            None,
            None,
            Some(sale_json(&sale)),
        )?;
        if let Some(payment_id) = payment_id {
            let payment = payments::load(session, &payment_id)?;
            session.audit(
                "payment.received",
                "payment",
                Some(&payment_id),
                Some(&location.branch_id),
                None,
                None,
                Some(payments::payment_json(&payment)),
            )?;
        }
        if let Some(credit) = &input.use_credit {
            session.audit(
                "payment.credit_applied",
                "sale",
                Some(&id),
                Some(&location.branch_id),
                None,
                None,
                Some(json!({"sale": number, "amount": format!("{} {}", session.currency, credit.trim())})),
            )?;
        }
        session.remember(request_id, input, &id)?;
        Ok(sale)
    })
}

// Reading ------------------------------------------------------------------------------

const SUMMARY: &str = "
  SELECT s.id,s.doc_number,s.status,s.version,s.branch_id,b.name,s.location_id,l.name,s.customer_id,
         NULLIF(s.customer_name,''),s.business_date,COALESCE(u.display_name,'Unknown'),
         CASE s.status WHEN 'posted' THEN w.display_name END,s.currency,s.total_minor,
         COALESCE((SELECT sum(r.total_minor) FROM sale_return r WHERE r.business_id=s.business_id AND r.sale_id=s.id),0),
         COALESCE((SELECT outstanding_minor FROM sale_balance o WHERE o.business_id=s.business_id AND o.sale_id=s.id),0),
         EXISTS(SELECT 1 FROM sale_return r WHERE r.business_id=s.business_id AND r.sale_id=s.id),
         NOT EXISTS(SELECT 1 FROM sale_line n WHERE n.business_id=s.business_id AND n.sale_id=s.id
                    AND n.qty_base>COALESCE((SELECT sum(x.qty_base) FROM sale_return_line x
                        WHERE x.business_id=n.business_id AND x.sale_line_id=n.id),0))
  FROM sale s
  JOIN branch b ON b.business_id=s.business_id AND b.id=s.branch_id
  JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
  LEFT JOIN app_user u ON u.business_id=s.business_id AND u.id=s.created_by
  LEFT JOIN app_user w ON w.business_id=s.business_id AND w.id=s.closed_by";

fn summary(row: &rusqlite::Row<'_>) -> Result<SaleSummary> {
    let currency: String = row.get(13)?;
    let status: String = row.get(2)?;
    let (total, returned, outstanding): (i64, i64, i64) =
        (row.get(14)?, row.get(15)?, row.get(16)?);
    let (any_return, all_returned): (bool, bool) = (row.get(17)?, row.get(18)?);
    let money = |minor| format_money(minor, &currency);
    Ok(SaleSummary {
        id: row.get(0)?,
        number: row.get(1)?,
        version: row.get(3)?,
        branch_id: row.get(4)?,
        branch_name: row.get(5)?,
        location_id: row.get(6)?,
        location_name: row.get(7)?,
        customer_id: row.get(8)?,
        customer_name: row.get(9)?,
        business_date: row.get(10)?,
        created_by_name: row.get(11)?,
        posted_by_name: row.get(12)?,
        total: money(total)?,
        returned: money(returned)?,
        outstanding: money(outstanding)?,
        payment_state: (status == "posted").then_some(match outstanding {
            0 => "paid",
            owed if owed == total => "unpaid",
            _ => "part_paid",
        }),
        return_state: match (any_return, all_returned) {
            (false, _) => "none",
            (true, false) => "partial",
            (true, true) => "full",
        },
        currency,
        status,
    })
}

pub(crate) fn load(session: &Session<'_>, id: &str) -> Result<Sale> {
    let mut statement = session
        .connection()
        .prepare(&format!("{SUMMARY} WHERE s.business_id=?1 AND s.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let summary = summary(rows.next()?.ok_or(OpsError::NotFound("sale"))?)?;
    let (note, subtotal, discount, posted_at): (String, i64, i64, Option<String>) =
        session.connection().query_row(
            "SELECT note,subtotal_minor,discount_minor,CASE status WHEN 'posted' THEN closed_at END
             FROM sale WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    let money = |minor| format_money(minor, &summary.currency);

    let mut lines = Vec::new();
    let mut statement = session.connection().prepare(
        "SELECT n.id,n.product_id,n.product_unit_id,n.sku,n.product_name,n.unit_name,n.entered_qty,n.list_price_minor,
                n.unit_price_minor,n.discount_minor,n.line_total_minor,a.display_name,n.override_by IS NOT NULL,
                u.symbol,n.qty_base,p.qty_scale,n.factor_num,n.factor_den,
                COALESCE((SELECT sum(x.qty_base) FROM sale_return_line x
                          WHERE x.business_id=n.business_id AND x.sale_line_id=n.id),0)
         FROM sale_line n
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         LEFT JOIN app_user a ON a.business_id=n.business_id AND a.id=n.override_by
         WHERE n.business_id=?1 AND n.sale_id=?2 ORDER BY n.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let mut any_returnable = false;
    while let Some(row) = rows.next()? {
        let (qty_base, scale): (i64, u32) = (row.get(14)?, row.get(15)?);
        let returned: i64 = row.get(18)?;
        let left = qty_base - returned;
        any_returnable |= left > 0;
        lines.push(SaleLine {
            id: row.get(0)?,
            product_id: row.get(1)?,
            product_unit_id: row.get(2)?,
            sku: row.get(3)?,
            product_name: row.get(4)?,
            unit_name: row.get(5)?,
            quantity: row.get(6)?,
            list_price: row.get::<_, Option<i64>>(7)?.map(money).transpose()?,
            unit_price: money(row.get(8)?)?,
            discount: money(row.get(9)?)?,
            total: money(row.get(10)?)?,
            override_by_name: row.get(11)?,
            is_override: row.get(12)?,
            base_unit: row.get(13)?,
            base_quantity: format_scaled(qty_base, scale),
            returned: format_scaled(returned, scale),
            returnable: format_scaled(left, scale),
            returnable_in_unit: amounts::from_base(left, row.get(16)?, row.get(17)?, scale),
        });
    }

    let payment_ids: Vec<String> = {
        let mut statement = session.connection().prepare(
            "SELECT p.id FROM payment p WHERE p.business_id=?1 AND (
               p.id IN (SELECT payment_id FROM allocation WHERE business_id=?1 AND sale_id=?2)
               OR p.sale_return_id IN (SELECT id FROM sale_return WHERE business_id=?1 AND sale_id=?2))
             ORDER BY p.rowid",
        )?;
        let rows = statement.query_map(params![session.business_id, id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let payments = payment_ids
        .iter()
        .map(|p| payments::load(session, p))
        .collect::<Result<_>>()?;

    let mut returns = Vec::new();
    let mut statement = session.connection().prepare(
        "SELECT id,doc_number,business_date,total_minor,reason FROM sale_return
         WHERE business_id=?1 AND sale_id=?2 ORDER BY rowid",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        returns.push(SaleReturnSummary {
            id: row.get(0)?,
            number: row.get(1)?,
            business_date: row.get(2)?,
            total: money(row.get(3)?)?,
            reason: row.get(4)?,
        });
    }

    let branch = Scope::Branch(&summary.branch_id);
    let (draft, posted) = (summary.status == "draft", summary.status == "posted");
    Ok(Sale {
        can_edit: draft && session.allows("sale.create", branch),
        can_post: draft && session.allows("sale.post", branch),
        can_receive_payment: summary.payment_state.is_some_and(|p| p != "paid")
            && session.allows("payment.receive", branch),
        can_return: posted && any_returnable && session.allows("return.create", branch),
        note,
        posted_at,
        subtotal: money(subtotal)?,
        discount: money(discount)?,
        lines,
        payments,
        returns,
        summary,
    })
}

pub fn get_sale(db: &Database, actor: &Actor, id: &str) -> Result<Sale> {
    context::read(db, actor, |session| {
        let sale = load(session, id)?;
        let branch = Scope::Branch(&sale.summary.branch_id);
        if !VIEW.iter().any(|code| session.allows(code, branch)) {
            return Err(OpsError::denied("sale.view"));
        }
        Ok(sale)
    })
}

pub fn list_sales(db: &Database, actor: &Actor, filter: &SaleFilter) -> Result<SalePage> {
    let limit = filter.limit.unwrap_or(50).clamp(1, 200);
    let some = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let (date_from, date_to) = (some(&filter.date_from), some(&filter.date_to));
    context::read(db, actor, |session| {
        let (all, branches) = session.branches_with(&VIEW);
        if !all && branches == "[]" {
            return Err(OpsError::denied("sale.view"));
        }
        if let Some(date) = &date_from {
            session.check_date("dateFrom", date)?;
        }
        if let Some(date) = &date_to {
            session.check_date("dateTo", date)?;
        }
        let mut statement = session.connection().prepare(&format!(
            "{SUMMARY}
             WHERE s.business_id=?1 AND (?2 OR s.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR instr(lower(COALESCE(s.doc_number,'')),?4)>0 OR instr(lower(s.customer_name),?4)>0)
               AND (?5 IS NULL OR s.status=?5) AND (?6 IS NULL OR s.customer_id=?6)
               AND (?7 IS NULL OR s.location_id=?7)
               AND (?8 IS NULL OR s.business_date>=?8) AND (?9 IS NULL OR s.business_date<=?9)
               AND (NOT ?10 OR EXISTS(SELECT 1 FROM sale_balance o WHERE o.business_id=s.business_id
                                      AND o.sale_id=s.id AND o.outstanding_minor>0))
             ORDER BY s.updated_at DESC,s.rowid DESC LIMIT ?11 OFFSET ?12"
        ))?;
        let mut rows = statement.query(params![
            session.business_id,
            all,
            branches,
            some(&filter.search).map(|s| s.to_lowercase()),
            some(&filter.status),
            some(&filter.customer_id),
            some(&filter.location_id),
            date_from,
            date_to,
            filter.unpaid_only,
            i64::from(limit) + 1,
            i64::from(filter.offset.unwrap_or(0))
        ])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            items.push(summary(row)?);
        }
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(SalePage { items, has_more })
    })
}
