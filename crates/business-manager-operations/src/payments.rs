//! Money received from customers, credit they hold, and refunds.
//!
//! An amount is never typed onto a sale: a payment or a credit is allocated to
//! it, and what is owed is the difference. The allocation triggers in migration
//! 0005 refuse anything that would settle more than is owed or was paid.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{format_money, parse_money};
use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::stock::next_number;
use crate::{OpsError, Result, money};

/// Recorded by hand; nothing talks to a bank or mobile-money service (D-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Cash,
    Bank,
    MobileMoney,
}

impl Method {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Bank => "bank",
            Self::MobileMoney => "mobile_money",
        }
    }
}

/// How money changed hands.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tender {
    pub method: Method,
    pub reference: Option<String>,
    /// The money account used. Left out, the branch's usual one for the method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    /// Confirms that a bank or mobile-money reference seen before is not a mistake.
    #[serde(default)]
    pub allow_repeated_reference: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AllocationInput {
    /// A posted sale or an opening debt.
    pub sale_id: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaymentInput {
    pub customer_id: String,
    pub branch_id: String,
    pub amount: String,
    pub tender: Tender,
    pub note: Option<String>,
    /// Which sales it settles. Leave out to settle the oldest first.
    pub allocations: Option<Vec<AllocationInput>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocation {
    /// `sale` or `opening`.
    pub kind: String,
    pub sale_id: String,
    pub sale_number: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub id: String,
    pub number: String,
    /// `in` from a customer, `out` for a refund.
    pub direction: String,
    pub method: String,
    pub reference: String,
    pub note: String,
    pub amount: String,
    pub currency: String,
    pub branch_id: String,
    pub branch_name: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub sale_return_id: Option<String>,
    pub business_date: String,
    pub created_by_name: String,
    pub is_reversed: bool,
    pub reversal_reason: Option<String>,
    pub reversed_by_name: Option<String>,
    pub allocations: Vec<PaymentAllocation>,
    pub can_reverse: bool,
}

// Building blocks shared with sales and returns ---------------------------------

/// What a posted sale or an opening debt still owes.
pub(crate) fn outstanding(session: &Session<'_>, debt_id: &str) -> Result<i64> {
    session
        .connection()
        .query_row(
            "SELECT outstanding_minor FROM customer_debt WHERE business_id=?1 AND debt_id=?2",
            params![session.business_id, debt_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(OpsError::NotFound("sale"))
}

pub(crate) struct NewPayment<'a> {
    pub branch_id: &'a str,
    pub customer_id: Option<&'a str>,
    pub incoming: bool,
    pub tender: &'a Tender,
    pub amount: i64,
    pub note: &'a str,
    pub sale_return_id: Option<&'a str>,
}

pub(crate) fn insert_payment(session: &Session<'_>, new: &NewPayment<'_>) -> Result<String> {
    if new.amount <= 0 {
        return Err(OpsError::invalid(
            "amount",
            "The amount must be above zero.",
        ));
    }
    let reference = optional_text(
        new.tender.reference.as_deref().unwrap_or_default(),
        "reference",
        "Reference",
        80,
    )?;
    if new.incoming && !reference.is_empty() && !new.tender.allow_repeated_reference {
        let earlier: Option<String> = session
            .connection()
            .query_row(
                "SELECT p.doc_number FROM payment p WHERE p.business_id=?1 AND p.method=?2
                   AND lower(p.reference)=lower(?3) AND p.reference<>'' AND p.direction='in'
                   AND NOT EXISTS (SELECT 1 FROM payment_reversal v WHERE v.business_id=p.business_id AND v.payment_id=p.id)
                 LIMIT 1",
                params![session.business_id, new.tender.method.as_str(), reference],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(number) = earlier {
            return Err(OpsError::conflict(format!(
                "Reference {reference} is already recorded on {number}. Confirm that this is a different payment."
            )));
        }
    }
    let (code, filter) = if new.incoming {
        ("PAY", "direction='in'")
    } else {
        ("RFD", "direction='out'")
    };
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO payment(id,business_id,branch_id,device_id,customer_id,direction,doc_number,method,reference,
             note,currency,amount_minor,sale_return_id,created_by,created_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![
            id,
            session.business_id,
            new.branch_id,
            session.device_id,
            new.customer_id,
            if new.incoming { "in" } else { "out" },
            next_number(session, "payment", filter, code)?,
            new.tender.method.as_str(),
            reference,
            new.note,
            session.currency,
            new.amount,
            new.sale_return_id,
            session.user_id,
            session.now,
            session.today
        ],
    )?;
    let (entry_type, change) = if new.incoming {
        ("customer_payment", new.amount)
    } else {
        ("customer_refund", -new.amount)
    };
    money::post_payment(
        session,
        new.branch_id,
        new.tender,
        entry_type,
        change,
        "payment",
        &id,
    )?;
    Ok(id)
}

#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Payment(&'a str),
    Credit(&'a str),
}
#[derive(Clone, Copy)]
pub(crate) enum Target<'a> {
    Sale(&'a str),
    Opening(&'a str),
    Refund(&'a str),
}

impl<'a> Target<'a> {
    fn debt(kind: &str, id: &'a str) -> Self {
        if kind == "opening" {
            Self::Opening(id)
        } else {
            Self::Sale(id)
        }
    }
}

pub(crate) fn allocate(
    session: &Session<'_>,
    from: Source<'_>,
    to: Target<'_>,
    amount: i64,
) -> Result<()> {
    let (payment, credit) = match from {
        Source::Payment(id) => (Some(id), None),
        Source::Credit(id) => (None, Some(id)),
    };
    let (sale, refund) = match to {
        Target::Sale(id) => (Some(id), None),
        Target::Refund(id) => (None, Some(id)),
        Target::Opening(id) => {
            session.connection().execute(
                "INSERT INTO opening_allocation(id,business_id,payment_id,credit_id,opening_id,amount_minor,created_by,created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![new_id()?, session.business_id, payment, credit, id, amount, session.user_id, session.now],
            )?;
            return Ok(());
        }
    };
    session.connection().execute(
        "INSERT INTO allocation(id,business_id,payment_id,credit_id,sale_id,refund_payment_id,amount_minor,created_by,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![new_id()?, session.business_id, payment, credit, sale, refund, amount, session.user_id, session.now],
    )?;
    Ok(())
}

/// Uses a customer's credit at one branch, oldest first. All or nothing.
pub(crate) fn use_credit(
    session: &Session<'_>,
    customer_id: &str,
    branch_id: &str,
    to: Target<'_>,
    amount: i64,
) -> Result<()> {
    if amount <= 0 {
        return Err(OpsError::invalid(
            "amount",
            "The amount must be above zero.",
        ));
    }
    let credits: Vec<(String, i64)> = {
        let mut statement = session.connection().prepare(
            "SELECT credit_id,available_minor FROM customer_credit_balance
             WHERE business_id=?1 AND customer_id=?2 AND branch_id=?3 AND available_minor>0
             ORDER BY created_at,credit_id",
        )?;
        let rows = statement.query_map(
            params![session.business_id, customer_id, branch_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let available: i64 = credits.iter().map(|c| c.1).sum();
    if amount > available {
        return Err(OpsError::invalid(
            "amount",
            format!(
                "The customer has {} {} of credit here.",
                session.currency,
                format_money(available, &session.currency)?
            ),
        ));
    }
    let mut left = amount;
    for (credit_id, available) in credits {
        if left == 0 {
            break;
        }
        let part = left.min(available);
        allocate(session, Source::Credit(&credit_id), to, part)?;
        left -= part;
    }
    Ok(())
}

fn require_customer(session: &Session<'_>, id: &str) -> Result<()> {
    let known: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM customer WHERE business_id=?1 AND id=?2)",
        params![session.business_id, id],
        |row| row.get(0),
    )?;
    if known {
        Ok(())
    } else {
        Err(OpsError::NotFound("customer"))
    }
}

pub(crate) fn load(session: &Session<'_>, id: &str) -> Result<Payment> {
    let (mut payment, amount) = session
        .connection()
        .query_row(
            "SELECT p.id,p.doc_number,p.direction,p.method,p.reference,p.note,p.amount_minor,p.currency,p.branch_id,b.name,
                    p.customer_id,c.name,p.sale_return_id,p.business_date,COALESCE(u.display_name,'Unknown'),
                    v.id IS NOT NULL,v.reason,w.display_name
             FROM payment p JOIN branch b ON b.business_id=p.business_id AND b.id=p.branch_id
             LEFT JOIN customer c ON c.business_id=p.business_id AND c.id=p.customer_id
             LEFT JOIN app_user u ON u.business_id=p.business_id AND u.id=p.created_by
             LEFT JOIN payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id
             LEFT JOIN app_user w ON w.business_id=v.business_id AND w.id=v.created_by
             WHERE p.business_id=?1 AND p.id=?2",
            params![session.business_id, id],
            |row| {
                Ok((
                    Payment {
                        id: row.get(0)?,
                        number: row.get(1)?,
                        direction: row.get(2)?,
                        method: row.get(3)?,
                        reference: row.get(4)?,
                        note: row.get(5)?,
                        amount: String::new(),
                        currency: row.get(7)?,
                        branch_id: row.get(8)?,
                        branch_name: row.get(9)?,
                        customer_id: row.get(10)?,
                        customer_name: row.get(11)?,
                        sale_return_id: row.get(12)?,
                        business_date: row.get(13)?,
                        created_by_name: row.get(14)?,
                        is_reversed: row.get(15)?,
                        reversal_reason: row.get(16)?,
                        reversed_by_name: row.get(17)?,
                        allocations: Vec::new(),
                        can_reverse: false,
                    },
                    row.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("payment"))?;
    payment.amount = format_money(amount, &payment.currency)?;
    payment.can_reverse = payment.direction == "in"
        && !payment.is_reversed
        && payment.customer_id.is_some()
        && session.allows("payment.reverse", Scope::Branch(&payment.branch_id));
    let mut statement = session.connection().prepare(
        "SELECT 'opening',o.id,o.doc_number,a.amount_minor,a.rowid FROM opening_allocation a
         JOIN customer_opening o ON o.business_id=a.business_id AND o.id=a.opening_id
         WHERE a.business_id=?1 AND a.payment_id=?2
         UNION ALL
         SELECT 'sale',s.id,s.doc_number,a.amount_minor,a.rowid FROM allocation a
         JOIN sale s ON s.business_id=a.business_id AND s.id=a.sale_id
         WHERE a.business_id=?1 AND a.payment_id=?2 ORDER BY 1,5",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        payment.allocations.push(PaymentAllocation {
            kind: row.get(0)?,
            sale_id: row.get(1)?,
            sale_number: row.get(2)?,
            amount: format_money(row.get(3)?, &payment.currency)?,
        });
    }
    Ok(payment)
}

pub(crate) fn payment_json(payment: &Payment) -> serde_json::Value {
    json!({
        "number": payment.number, "method": payment.method, "reference": payment.reference,
        "amount": format!("{} {}", payment.currency, payment.amount), "customer": payment.customer_name,
        "sales": payment.allocations.iter()
            .map(|a| json!({"sale": a.sale_number, "amount": a.amount})).collect::<Vec<_>>(),
    })
}

// Operations --------------------------------------------------------------------

pub fn get_payment(db: &Database, actor: &Actor, id: &str) -> Result<Payment> {
    context::read(db, actor, |session| {
        let payment = load(session, id)?;
        if !session.allows("payment.receive", Scope::Branch(&payment.branch_id)) {
            session.require("sale.view", Scope::Branch(&payment.branch_id))?;
        }
        Ok(payment)
    })
}

/// Records a customer's payment against one or more of their unpaid sales at a
/// branch. More than is owed is refused rather than held (AC-35).
pub fn record_payment(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &PaymentInput,
) -> Result<Payment> {
    context::write(db, actor, "Receive payment", |session| {
        session.require("payment.receive", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load(session, &id);
        }
        require_customer(session, &input.customer_id)?;
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            240,
        )?;
        let owed: Vec<(String, String, i64, String)> = {
            let mut statement = session.connection().prepare(
                "SELECT debt_id,doc_number,outstanding_minor,kind FROM customer_debt
                 WHERE business_id=?1 AND customer_id=?2 AND branch_id=?3 AND outstanding_minor>0
                 ORDER BY at,doc_number",
            )?;
            let rows = statement.query_map(
                params![session.business_id, input.customer_id, input.branch_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let total_owed: i64 = owed.iter().map(|o| o.2).sum();
        if amount > total_owed {
            return Err(OpsError::invalid(
                "amount",
                format!(
                    "The customer owes {} {} at this branch.",
                    session.currency,
                    format_money(total_owed, &session.currency)?
                ),
            ));
        }
        let parts: Vec<(String, i64)> = match &input.allocations {
            Some(chosen) if !chosen.is_empty() => {
                let mut parts: Vec<(String, i64)> = Vec::with_capacity(chosen.len());
                for part in chosen {
                    let (sale_id, number, open, _) = owed
                        .iter()
                        .find(|o| o.0 == part.sale_id)
                        .ok_or(OpsError::NotFound("unpaid sale"))?;
                    if parts.iter().any(|p| p.0 == *sale_id) {
                        return Err(OpsError::invalid(
                            "allocations",
                            format!("{number} is listed twice."),
                        ));
                    }
                    let value = parse_money(&part.amount, &session.currency, "allocations")?;
                    if value == 0 || value > *open {
                        return Err(OpsError::invalid(
                            "allocations",
                            format!(
                                "{number} has {} {} unpaid.",
                                session.currency,
                                format_money(*open, &session.currency)?
                            ),
                        ));
                    }
                    parts.push((sale_id.clone(), value));
                }
                if parts.iter().map(|p| i128::from(p.1)).sum::<i128>() != i128::from(amount) {
                    return Err(OpsError::invalid(
                        "allocations",
                        "The amounts per sale must add up to the payment.",
                    ));
                }
                parts
            }
            _ => {
                let mut left = amount;
                owed.iter()
                    .map_while(|(id, _, open, _)| {
                        let part = left.min(*open);
                        left -= part;
                        (part > 0).then(|| (id.clone(), part))
                    })
                    .collect()
            }
        };
        let id = insert_payment(
            session,
            &NewPayment {
                branch_id: &input.branch_id,
                customer_id: Some(&input.customer_id),
                incoming: true,
                tender: &input.tender,
                amount,
                note: &note,
                sale_return_id: None,
            },
        )?;
        for (sale_id, part) in &parts {
            let kind = owed
                .iter()
                .find(|o| o.0 == *sale_id)
                .map_or("sale", |o| o.3.as_str());
            allocate(
                session,
                Source::Payment(&id),
                Target::debt(kind, sale_id),
                *part,
            )?;
        }
        let payment = load(session, &id)?;
        session.audit(
            "payment.received",
            "payment",
            Some(&id),
            Some(&input.branch_id),
            Some(&note),
            None,
            Some(payment_json(&payment)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(payment)
    })
}

/// Undoes a payment recorded by mistake. The payment stays; its sales are owed again.
pub fn reverse_payment(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<Payment> {
    context::write(db, actor, "Reverse payment", |session| {
        let before = load(session, id)?;
        session.require("payment.reverse", Scope::Branch(&before.branch_id))?;
        let reason = text(reason, "reason", "Reason", 240)?;
        if before.direction != "in" {
            return Err(OpsError::conflict("A refund cannot be reversed."));
        }
        if before.is_reversed {
            return Err(OpsError::conflict("This payment is already reversed."));
        }
        if before.customer_id.is_none() {
            return Err(OpsError::conflict(
                "This sale has no customer to owe the money. Record a return instead.",
            ));
        }
        session.connection().execute(
            "INSERT INTO payment_reversal(id,business_id,payment_id,reason,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![new_id()?, session.business_id, id, reason, session.user_id, session.now, session.today],
        )?;
        money::reverse_source(session, "payment", id)?;
        session.audit(
            "payment.reversed",
            "payment",
            Some(id),
            Some(&before.branch_id),
            Some(&reason),
            Some(payment_json(&before)),
            Some(json!({"status": "reversed"})),
        )?;
        load(session, id)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyCreditInput {
    /// A posted sale or an opening debt.
    pub sale_id: String,
    pub amount: String,
}

/// Settles part or all of a sale or an opening debt with credit the customer holds at that branch.
/// Returns what the sale still owes.
pub fn apply_credit(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &ApplyCreditInput,
) -> Result<String> {
    context::write(db, actor, "Use customer credit", |session| {
        let (branch_id, customer_id, number, kind): (String, Option<String>, String, String) = session
            .connection()
            .query_row(
                "SELECT branch_id,customer_id,doc_number,kind FROM customer_debt WHERE business_id=?1 AND debt_id=?2",
                params![session.business_id, input.sale_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or(OpsError::NotFound("sale"))?;
        session.require("payment.allocate", Scope::Branch(&branch_id))?;
        if session.replay(request_id, input)?.is_none() {
            let customer_id =
                customer_id.ok_or_else(|| OpsError::conflict("This sale has no customer."))?;
            let amount = parse_money(&input.amount, &session.currency, "amount")?;
            let owed = outstanding(session, &input.sale_id)?;
            if amount > owed {
                return Err(OpsError::invalid(
                    "amount",
                    format!(
                        "{number} has {} {} unpaid.",
                        session.currency,
                        format_money(owed, &session.currency)?
                    ),
                ));
            }
            use_credit(
                session,
                &customer_id,
                &branch_id,
                Target::debt(&kind, &input.sale_id),
                amount,
            )?;
            session.audit(
                "payment.credit_applied",
                if kind == "opening" { "customer" } else { "sale" },
                Some(if kind == "opening" { &customer_id } else { &input.sale_id }),
                Some(&branch_id),
                None,
                None,
                Some(json!({"sale": number, "amount": format!("{} {}", session.currency, format_money(amount, &session.currency)?)})),
            )?;
            session.remember(request_id, input, &input.sale_id)?;
        }
        format_money(outstanding(session, &input.sale_id)?, &session.currency)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefundCreditInput {
    pub customer_id: String,
    pub branch_id: String,
    pub amount: String,
    pub tender: Tender,
    pub reason: String,
}

/// Pays out credit the customer chose to keep earlier.
pub fn refund_credit(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &RefundCreditInput,
) -> Result<Payment> {
    context::write(db, actor, "Refund customer credit", |session| {
        session.require("refund.issue", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load(session, &id);
        }
        require_customer(session, &input.customer_id)?;
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        let reason = text(&input.reason, "reason", "Reason", 240)?;
        let id = insert_payment(
            session,
            &NewPayment {
                branch_id: &input.branch_id,
                customer_id: Some(&input.customer_id),
                incoming: false,
                tender: &input.tender,
                amount,
                note: &reason,
                sale_return_id: None,
            },
        )?;
        use_credit(
            session,
            &input.customer_id,
            &input.branch_id,
            Target::Refund(&id),
            amount,
        )?;
        let payment = load(session, &id)?;
        session.audit(
            "payment.refunded",
            "payment",
            Some(&id),
            Some(&input.branch_id),
            Some(&reason),
            None,
            Some(payment_json(&payment)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(payment)
    })
}
