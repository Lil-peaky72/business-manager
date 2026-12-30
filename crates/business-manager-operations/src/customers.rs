//! Customers, what they may buy on credit, what they owe and their statements.
//!
//! Balances are derived from sales, payments and returns every time. Until the
//! owner decides whether branches share balances, a branch user sees only the
//! amounts of their own branches.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{format_money, parse_money};
use crate::context::{self, Scope, Session, check_version, new_id, optional_text, text};
use crate::stock::next_number;
use crate::{OpsError, Result, payables};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub note: String,
    pub is_active: bool,
    pub version: i64,
    pub credit_allowed: bool,
    /// `None` means no limit has been set.
    pub credit_limit: Option<String>,
    /// Unpaid on posted sales and opening debts.
    pub owed: String,
    /// Credit from returns that has not been used or refunded.
    pub credit: String,
    /// `owed - credit`; negative when the business owes the customer.
    pub balance: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomerInput {
    pub name: String,
    pub phone: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomerFilter {
    pub search: Option<String>,
    /// `active`, `inactive` or anything else for all.
    pub status: Option<String>,
    /// Only customers with an unpaid amount.
    #[serde(default)]
    pub owing_only: bool,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerPage {
    pub items: Vec<Customer>,
    pub has_more: bool,
}

const COLUMNS: &str = "
  SELECT c.id,c.name,c.phone,c.note,c.is_active,c.version,c.credit_allowed,c.credit_limit_minor,
    COALESCE((SELECT sum(b.outstanding_minor) FROM customer_debt b WHERE b.business_id=c.business_id
      AND b.customer_id=c.id AND (?2 OR b.branch_id IN (SELECT value FROM json_each(?3)))),0) AS owed,
    COALESCE((SELECT sum(k.available_minor) FROM customer_credit_balance k WHERE k.business_id=c.business_id
      AND k.customer_id=c.id AND (?2 OR k.branch_id IN (SELECT value FROM json_each(?3)))),0) AS credit
  FROM customer c WHERE c.business_id=?1";

/// Everything read from a row, before money is formatted.
struct Raw {
    customer: Customer,
    limit: Option<i64>,
    owed: i64,
    credit: i64,
}

fn raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        customer: Customer {
            id: row.get(0)?,
            name: row.get(1)?,
            phone: row.get(2)?,
            note: row.get(3)?,
            is_active: row.get(4)?,
            version: row.get(5)?,
            credit_allowed: row.get(6)?,
            credit_limit: None,
            owed: String::new(),
            credit: String::new(),
            balance: String::new(),
        },
        limit: row.get(7)?,
        owed: row.get(8)?,
        credit: row.get(9)?,
    })
}

fn finish(session: &Session<'_>, raw: Raw) -> Result<Customer> {
    let money = |minor| format_money(minor, &session.currency);
    Ok(Customer {
        credit_limit: raw.limit.map(money).transpose()?,
        owed: money(raw.owed)?,
        credit: money(raw.credit)?,
        balance: money(raw.owed - raw.credit)?,
        ..raw.customer
    })
}

fn load(session: &Session<'_>, id: &str) -> Result<Customer> {
    let (all, branches) = session.branches_with(&["customer.view"]);
    let found = session
        .connection()
        .query_row(
            &format!("{COLUMNS} AND c.id=?4"),
            params![session.business_id, all, branches, id],
            raw,
        )
        .optional()?
        .ok_or(OpsError::NotFound("customer"))?;
    finish(session, found)
}

pub fn list_customers(
    db: &Database,
    actor: &Actor,
    filter: &CustomerFilter,
) -> Result<CustomerPage> {
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let status = filter.status.as_deref().and_then(|s| match s {
        "active" => Some(true),
        "inactive" => Some(false),
        _ => None,
    });
    context::read(db, actor, |session| {
        session.require("customer.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["customer.view"]);
        let mut statement = session.connection().prepare(&format!(
            "SELECT * FROM ({COLUMNS}
               AND (?4 IS NULL OR instr(lower(c.name),?4)>0 OR instr(lower(c.phone),?4)>0)
               AND (?5 IS NULL OR c.is_active=?5))
             WHERE NOT ?6 OR owed>0
             ORDER BY lower(name), id LIMIT ?7 OFFSET ?8"
        ))?;
        let mut rows = statement
            .query_map(
                params![
                    session.business_id,
                    all,
                    branches,
                    search,
                    status,
                    filter.owing_only,
                    i64::from(limit) + 1,
                    i64::from(filter.offset.unwrap_or(0))
                ],
                raw,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        Ok(CustomerPage {
            items: rows
                .into_iter()
                .map(|r| finish(session, r))
                .collect::<Result<_>>()?,
            has_more,
        })
    })
}

pub fn get_customer(db: &Database, actor: &Actor, id: &str) -> Result<Customer> {
    context::read(db, actor, |session| {
        session.require("customer.view", Scope::Any)?;
        load(session, id)
    })
}

struct Clean {
    name: String,
    phone: String,
    note: String,
}

fn clean(session: &Session<'_>, input: &CustomerInput, except: Option<&str>) -> Result<Clean> {
    let clean = Clean {
        name: text(&input.name, "name", "Customer name", 160)?,
        phone: optional_text(
            input.phone.as_deref().unwrap_or_default(),
            "phone",
            "Phone",
            40,
        )?,
        note: optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            500,
        )?,
    };
    // Two customers may share a name, but not a name and phone.
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM customer WHERE business_id=?1 AND lower(name)=lower(?2)
         AND phone=?3 AND id IS NOT ?4)",
        params![session.business_id, clean.name, clean.phone, except],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict(
            "A customer with this name and phone already exists.",
        ));
    }
    Ok(clean)
}

fn details(customer: &Customer) -> serde_json::Value {
    json!({"name": customer.name, "phone": customer.phone, "note": customer.note})
}

pub fn create_customer(
    db: &mut Database,
    actor: &Actor,
    input: &CustomerInput,
) -> Result<Customer> {
    context::write(db, actor, "Add customer", |session| {
        insert_customer(session, input)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn insert_customer(session: &Session<'_>, input: &CustomerInput) -> Result<Customer> {
    session.require("customer.create", Scope::Any)?;
    let clean = clean(session, input, None)?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO customer(id,business_id,name,phone,note,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?6)",
        params![
            id,
            session.business_id,
            clean.name,
            clean.phone,
            clean.note,
            session.now
        ],
    )?;
    let created = load(session, &id)?;
    session.audit(
        "customer.created",
        "customer",
        Some(&id),
        None,
        None,
        None,
        Some(details(&created)),
    )?;
    Ok(created)
}

pub fn update_customer(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    input: &CustomerInput,
) -> Result<Customer> {
    context::write(db, actor, "Edit customer", |session| {
        session.require("customer.update", Scope::Business)?;
        let before = load(session, id)?;
        check_version(version, before.version)?;
        let clean = clean(session, input, Some(id))?;
        session.connection().execute(
            "UPDATE customer SET name=?3,phone=?4,note=?5,version=version+1,updated_at=?6
             WHERE business_id=?1 AND id=?2",
            params![
                session.business_id,
                id,
                clean.name,
                clean.phone,
                clean.note,
                session.now
            ],
        )?;
        let after = load(session, id)?;
        session.audit(
            "customer.updated",
            "customer",
            Some(id),
            None,
            None,
            Some(details(&before)),
            Some(details(&after)),
        )?;
        Ok(after)
    })
}

/// An inactive customer cannot buy, but can still pay what they owe.
pub fn set_customer_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<Customer> {
    let operation = if active {
        "Activate customer"
    } else {
        "Deactivate customer"
    };
    context::write(db, actor, operation, |session| {
        session.require("customer.update", Scope::Business)?;
        let before = load(session, id)?;
        check_version(version, before.version)?;
        if before.is_active == active {
            return Ok(before);
        }
        session.connection().execute(
            "UPDATE customer SET is_active=?3,version=version+1,updated_at=?4 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, active, session.now],
        )?;
        let action = if active {
            "customer.activated"
        } else {
            "customer.deactivated"
        };
        session.audit(
            action,
            "customer",
            Some(id),
            None,
            None,
            Some(json!({"active": before.is_active})),
            Some(json!({"active": active})),
        )?;
        load(session, id)
    })
}

/// Credit is off until someone with this permission turns it on.
pub fn configure_credit(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    allowed: bool,
    limit: Option<&str>,
) -> Result<Customer> {
    context::write(db, actor, "Set customer credit", |session| {
        set_credit(session, id, version, allowed, limit)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn set_credit(
    session: &Session<'_>,
    id: &str,
    version: i64,
    allowed: bool,
    limit: Option<&str>,
) -> Result<Customer> {
    session.require("customer.credit.configure", Scope::Business)?;
    let before = load(session, id)?;
    check_version(version, before.version)?;
    let limit = limit
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| parse_money(l, &session.currency, "creditLimit"))
        .transpose()?;
    session.connection().execute(
            "UPDATE customer SET credit_allowed=?3,credit_limit_minor=?4,version=version+1,updated_at=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, allowed, limit, session.now],
        )?;
    let after = load(session, id)?;
    let summary =
        |c: &Customer| json!({"creditAllowed": c.credit_allowed, "creditLimit": c.credit_limit});
    session.audit(
        "customer.credit_changed",
        "customer",
        Some(id),
        None,
        None,
        Some(summary(&before)),
        Some(summary(&after)),
    )?;
    Ok(after)
}

// Opening debts ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpeningInput {
    pub customer_id: String,
    pub branch_id: String,
    pub amount: String,
    /// Since when it is owed. Today or earlier.
    pub owed_since: String,
    pub note: Option<String>,
}

/// What a customer already owed before the business used this program.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opening {
    pub id: String,
    pub number: String,
    pub branch_id: String,
    pub branch_name: String,
    pub owed_since: String,
    pub amount: String,
    pub outstanding: String,
    pub note: String,
    pub created_by_name: String,
    /// Why it was removed, if it was.
    pub removed_reason: Option<String>,
    /// Nothing was settled on it yet, and this person may.
    pub can_remove: bool,
}

const OPENING: &str = "
  SELECT o.id,o.doc_number,o.branch_id,b.name,o.business_date,o.amount_minor,COALESCE(d.outstanding_minor,0),o.note,
         COALESCE(u.display_name,'Unknown'),v.reason,o.currency,o.customer_id
  FROM customer_opening o JOIN branch b ON b.business_id=o.business_id AND b.id=o.branch_id
  LEFT JOIN customer_debt d ON d.business_id=o.business_id AND d.kind='opening' AND d.debt_id=o.id
  LEFT JOIN customer_opening_reversal v ON v.business_id=o.business_id AND v.opening_id=o.id
  LEFT JOIN app_user u ON u.business_id=o.business_id AND u.id=o.created_by
  WHERE o.business_id=?1";

fn opening(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<Opening> {
    let currency: String = row.get(10)?;
    let (amount, outstanding): (i64, i64) = (row.get(5)?, row.get(6)?);
    let removed_reason: Option<String> = row.get(9)?;
    Ok(Opening {
        id: row.get(0)?,
        number: row.get(1)?,
        branch_id: row.get(2)?,
        branch_name: row.get(3)?,
        owed_since: row.get(4)?,
        amount: format_money(amount, &currency)?,
        outstanding: format_money(outstanding, &currency)?,
        note: row.get(7)?,
        created_by_name: row.get(8)?,
        can_remove: removed_reason.is_none()
            && amount == outstanding
            && session.allows("customer.credit.configure", Scope::Business),
        removed_reason,
    })
}

fn load_opening(session: &Session<'_>, id: &str) -> Result<(Opening, String)> {
    let mut statement = session
        .connection()
        .prepare(&format!("{OPENING} AND o.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => Ok((opening(session, row)?, row.get(11)?)),
        None => Err(OpsError::NotFound("opening debt")),
    }
}

/// The opening debts of one customer, oldest first, removed ones included.
pub fn customer_openings(db: &Database, actor: &Actor, customer_id: &str) -> Result<Vec<Opening>> {
    context::read(db, actor, |session| {
        session.require("customer.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["customer.view"]);
        let mut statement = session.connection().prepare(&format!(
            "{OPENING} AND o.customer_id=?2 AND (?3 OR o.branch_id IN (SELECT value FROM json_each(?4)))
             ORDER BY o.business_date,o.doc_number"
        ))?;
        let mut rows = statement.query(params![session.business_id, customer_id, all, branches])?;
        let mut openings = Vec::new();
        while let Some(row) = rows.next()? {
            openings.push(opening(session, row)?);
        }
        Ok(openings)
    })
}

/// Writes an opening debt inside the caller's transaction, which must have
/// checked the permission.
pub(crate) fn insert_opening(session: &Session<'_>, input: &OpeningInput) -> Result<String> {
    let known: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM customer WHERE business_id=?1 AND id=?2)",
        params![session.business_id, input.customer_id],
        |row| row.get(0),
    )?;
    if !known {
        return Err(OpsError::NotFound("customer"));
    }
    payables::require_branch(session, &input.branch_id)?;
    let amount = parse_money(&input.amount, &session.currency, "amount")?;
    if amount == 0 {
        return Err(OpsError::invalid(
            "amount",
            "The amount must be above zero.",
        ));
    }
    let since = session.past_date("owedSince", &input.owed_since)?;
    let note = optional_text(
        input.note.as_deref().unwrap_or_default(),
        "note",
        "Note",
        240,
    )?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO customer_opening(id,business_id,branch_id,device_id,customer_id,doc_number,note,currency,
             amount_minor,created_by,created_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            id,
            session.business_id,
            input.branch_id,
            session.device_id,
            input.customer_id,
            next_number(session, "customer_opening", "1=1", "OWE")?,
            note,
            session.currency,
            amount,
            session.user_id,
            session.now,
            since
        ],
    )?;
    let (done, _) = load_opening(session, &id)?;
    let customer = load(session, &input.customer_id)?;
    session.audit(
        "customer.opening_recorded",
        "customer",
        Some(&input.customer_id),
        Some(&input.branch_id),
        Some(&note),
        None,
        Some(
            json!({"number": done.number, "customer": customer.name, "owedSince": done.owed_since,
            "amount": format!("{} {}", session.currency, done.amount)}),
        ),
    )?;
    Ok(id)
}

/// Records what a customer already owed. It raises what they owe; it is not a
/// sale, moves no stock or money, and appears in no sales report.
pub fn record_opening(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &OpeningInput,
) -> Result<Opening> {
    context::write(db, actor, "Record opening debt", |session| {
        session.require("customer.credit.configure", Scope::Business)?;
        let id = match session.replay(request_id, input)? {
            Some(id) => id,
            None => {
                let id = insert_opening(session, input)?;
                session.remember(request_id, input, &id)?;
                id
            }
        };
        Ok(load_opening(session, &id)?.0)
    })
}

/// Undoes an opening debt entered by mistake, while nothing was settled on it.
pub fn remove_opening(db: &mut Database, actor: &Actor, id: &str, reason: &str) -> Result<Opening> {
    context::write(db, actor, "Remove opening debt", |session| {
        session.require("customer.credit.configure", Scope::Business)?;
        let (before, customer_id) = load_opening(session, id)?;
        let reason = text(reason, "reason", "Reason", 240)?;
        if before.removed_reason.is_some() {
            return Err(OpsError::conflict("This opening debt was already removed."));
        }
        if !before.can_remove {
            return Err(OpsError::conflict(
                "Something was already paid on this opening debt. Reverse the payment first.",
            ));
        }
        session.connection().execute(
            "INSERT INTO customer_opening_reversal(id,business_id,opening_id,reason,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![new_id()?, session.business_id, id, reason, session.user_id, session.now, session.today],
        )?;
        session.audit(
            "customer.opening_removed",
            "customer",
            Some(&customer_id),
            Some(&before.branch_id),
            Some(&reason),
            Some(json!({"number": before.number, "amount": format!("{} {}", session.currency, before.amount)})),
            None,
        )?;
        Ok(load_opening(session, id)?.0)
    })
}

// Statement --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementEntry {
    /// `opening`, `opening_reversal`, `sale`, `payment`, `payment_reversal`, `return` or `refund`.
    pub kind: String,
    /// The sale, payment or return this entry came from.
    pub source_id: String,
    pub number: String,
    pub business_date: String,
    pub branch_name: String,
    /// Signed: positive raises what the customer owes.
    pub change: String,
    pub balance: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    pub customer: Customer,
    pub currency: String,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub opening_balance: String,
    pub closing_balance: String,
    pub entries: Vec<StatementEntry>,
}

/// Every event that changed what the customer owes, in the order it happened.
pub fn customer_statement(
    db: &Database,
    actor: &Actor,
    id: &str,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<Statement> {
    let from = date_from.map(str::trim).filter(|d| !d.is_empty());
    let to = date_to.map(str::trim).filter(|d| !d.is_empty());
    context::read(db, actor, |session| {
        session.require("customer.view", Scope::Any)?;
        if let Some(from) = from {
            session.check_date("dateFrom", from)?;
        }
        if let Some(to) = to {
            session.check_date("dateTo", to)?;
        }
        let customer = load(session, id)?;
        let (all, branches) = session.branches_with(&["customer.view"]);
        let mut statement = session.connection().prepare(
            "SELECT e.kind,e.id,e.number,e.business_date,b.name,e.change FROM (
               SELECT 'sale' AS kind,1 AS step,id,doc_number AS number,business_date,closed_at AS at,branch_id,total_minor AS change
                 FROM sale WHERE business_id=?1 AND customer_id=?2 AND status='posted'
               UNION ALL
               SELECT 'opening',0,id,doc_number,business_date,business_date,branch_id,amount_minor
                 FROM customer_opening WHERE business_id=?1 AND customer_id=?2
               UNION ALL
               SELECT 'opening_reversal',0,o.id,o.doc_number,o.business_date,o.business_date||'Z',o.branch_id,-o.amount_minor
                 FROM customer_opening_reversal v JOIN customer_opening o ON o.business_id=v.business_id AND o.id=v.opening_id
                 WHERE v.business_id=?1 AND o.customer_id=?2
               UNION ALL
               SELECT 'return',2,r.id,r.doc_number,r.business_date,r.created_at,r.branch_id,-r.total_minor
                 FROM sale_return r JOIN sale s ON s.business_id=r.business_id AND s.id=r.sale_id
                 WHERE r.business_id=?1 AND s.customer_id=?2
               UNION ALL
               SELECT CASE direction WHEN 'in' THEN 'payment' ELSE 'refund' END,3,id,doc_number,business_date,created_at,branch_id,
                      CASE direction WHEN 'in' THEN -amount_minor ELSE amount_minor END
                 FROM payment WHERE business_id=?1 AND customer_id=?2
               UNION ALL
               SELECT 'payment_reversal',4,p.id,p.doc_number,v.business_date,v.created_at,p.branch_id,p.amount_minor
                 FROM payment_reversal v JOIN payment p ON p.business_id=v.business_id AND p.id=v.payment_id
                 WHERE v.business_id=?1 AND p.customer_id=?2
             ) e JOIN branch b ON b.business_id=?1 AND b.id=e.branch_id
             WHERE ?3 OR e.branch_id IN (SELECT value FROM json_each(?4))
             ORDER BY e.at,e.step,e.number",
        )?;
        let mut rows = statement.query(params![session.business_id, id, all, branches])?;
        let money = |minor| format_money(minor, &session.currency);
        let (mut balance, mut opening) = (0_i64, 0_i64);
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let date: String = row.get(3)?;
            let change: i64 = row.get(5)?;
            if to.is_some_and(|to| date.as_str() > to) {
                continue;
            }
            balance += change;
            if from.is_some_and(|from| date.as_str() < from) {
                opening = balance;
                continue;
            }
            entries.push(StatementEntry {
                kind: row.get(0)?,
                source_id: row.get(1)?,
                number: row.get(2)?,
                business_date: date,
                branch_name: row.get(4)?,
                change: money(change)?,
                balance: money(balance)?,
            });
        }
        Ok(Statement {
            customer,
            currency: session.currency.clone(),
            date_from: from.map(str::to_owned),
            date_to: to.map(str::to_owned),
            opening_balance: money(opening)?,
            closing_balance: money(balance)?,
            entries,
        })
    })
}
