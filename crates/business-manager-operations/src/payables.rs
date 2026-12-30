//! What suppliers charged, what was paid, credits they owe and goods sent back.
//!
//! An amount owed is never typed: an invoice raises it, and payments and credits
//! are allocated against invoices. The triggers in migration 0007 refuse
//! anything that would settle more than is owed, invoice more than was
//! delivered, or send back more than was received.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, format_money, format_scaled, parse_money};
use crate::context::{self, Scope, Session, new_id, optional_text, text};
use crate::payments::Tender;
use crate::purchasing::{Page, PurchaseFilter, page};
use crate::stock::{self, next_number};
use crate::{OpsError, Result, money};

fn supplier_terms(session: &Session<'_>, id: &str) -> Result<Option<i64>> {
    session
        .connection()
        .query_row(
            "SELECT payment_terms_days FROM supplier WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(OpsError::NotFound("supplier"))
}

pub(crate) fn require_branch(session: &Session<'_>, id: &str) -> Result<()> {
    let active: Option<bool> = session
        .connection()
        .query_row(
            "SELECT is_active FROM branch WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| row.get(0),
        )
        .optional()?;
    match active {
        Some(true) => Ok(()),
        Some(false) => Err(OpsError::conflict("This branch is inactive.")),
        None => Err(OpsError::NotFound("branch")),
    }
}

// Invoices -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvoiceLineInput {
    /// The delivery line being charged for. Leave out for charges such as transport.
    pub receipt_line_id: Option<String>,
    /// In the unit that was delivered.
    pub quantity: Option<String>,
    #[serde(default)]
    pub in_base_units: bool,
    pub description: Option<String>,
    /// What the supplier charged for the whole line.
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvoiceInput {
    pub supplier_id: String,
    pub branch_id: String,
    /// The number on the supplier's paper.
    pub supplier_reference: Option<String>,
    pub invoice_date: String,
    /// Left out, it follows the supplier's payment terms.
    pub due_date: Option<String>,
    pub note: Option<String>,
    /// The total printed on the paper. It must equal the lines.
    pub total: String,
    pub lines: Vec<InvoiceLineInput>,
    /// Confirms that a supplier reference seen before is not a mistake.
    #[serde(default)]
    pub allow_repeated_reference: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceLine {
    pub receipt_line_id: Option<String>,
    pub receipt_number: Option<String>,
    pub sku: Option<String>,
    pub description: String,
    pub quantity: Option<String>,
    pub base_unit: Option<String>,
    pub amount: String,
    /// What the delivery's recorded cost makes it, when that is known.
    pub expected_amount: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invoice {
    pub id: String,
    pub number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub branch_id: String,
    pub branch_name: String,
    pub supplier_reference: String,
    pub invoice_date: String,
    pub due_date: Option<String>,
    pub is_overdue: bool,
    pub note: String,
    pub currency: String,
    pub total: String,
    pub outstanding: String,
    /// Owed from before the business used this program.
    pub is_opening: bool,
    /// `unpaid`, `part_paid`, `paid` or `reversed`.
    pub payment_state: &'static str,
    pub business_date: String,
    pub created_by_name: String,
    pub reversal_reason: Option<String>,
    pub reversed_by_name: Option<String>,
    pub lines: Vec<InvoiceLine>,
    pub can_pay: bool,
    pub can_reverse: bool,
}

const INVOICE_SELECT: &str = "
  SELECT i.id,i.doc_number,i.supplier_id,s.name,i.branch_id,b.name,i.supplier_reference,i.invoice_date,i.due_date,i.note,
         i.currency,i.total_minor,k.outstanding_minor,i.business_date,COALESCE(c.display_name,'Unknown'),v.reason,w.display_name,
         EXISTS(SELECT 1 FROM supplier_invoice_line x JOIN supplier_return_line t ON t.business_id=x.business_id
                AND t.receipt_line_id=x.receipt_line_id AND t.credit_minor>0 WHERE x.business_id=i.business_id AND x.invoice_id=i.id),
         i.is_opening
  FROM supplier_invoice i
  JOIN supplier s ON s.business_id=i.business_id AND s.id=i.supplier_id
  JOIN branch b ON b.business_id=i.business_id AND b.id=i.branch_id
  LEFT JOIN supplier_invoice_balance k ON k.business_id=i.business_id AND k.invoice_id=i.id
  LEFT JOIN app_user c ON c.business_id=i.business_id AND c.id=i.created_by
  LEFT JOIN supplier_invoice_reversal v ON v.business_id=i.business_id AND v.invoice_id=i.id
  LEFT JOIN app_user w ON w.business_id=v.business_id AND w.id=v.created_by
  WHERE i.business_id=?1";

fn invoice_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<Invoice> {
    let currency: String = row.get(10)?;
    let total: i64 = row.get(11)?;
    // No balance row means the invoice was reversed.
    let outstanding: Option<i64> = row.get(12)?;
    let returned: bool = row.get(17)?;
    let branch_id: String = row.get(4)?;
    let due_date: Option<String> = row.get(8)?;
    let open = outstanding.is_some_and(|o| o > 0);
    let allows = |code| session.allows(code, Scope::Branch(&branch_id));
    Ok(Invoice {
        id: row.get(0)?,
        number: row.get(1)?,
        supplier_id: row.get(2)?,
        supplier_name: row.get(3)?,
        branch_name: row.get(5)?,
        supplier_reference: row.get(6)?,
        invoice_date: row.get(7)?,
        is_overdue: open && due_date.as_ref().is_some_and(|d| *d < session.today),
        due_date,
        note: row.get(9)?,
        total: format_money(total, &currency)?,
        outstanding: format_money(outstanding.unwrap_or(0), &currency)?,
        is_opening: row.get(18)?,
        payment_state: match outstanding {
            None => "reversed",
            Some(0) => "paid",
            Some(o) if o == total => "unpaid",
            Some(_) => "part_paid",
        },
        business_date: row.get(13)?,
        created_by_name: row.get(14)?,
        reversal_reason: row.get(15)?,
        reversed_by_name: row.get(16)?,
        lines: Vec::new(),
        can_pay: open && allows("supplier_payment.record"),
        can_reverse: outstanding == Some(total) && !returned && allows("supplier_invoice.reverse"),
        currency,
        branch_id,
    })
}

fn load_invoice(session: &Session<'_>, id: &str) -> Result<Invoice> {
    let mut statement = session
        .connection()
        .prepare(&format!("{INVOICE_SELECT} AND i.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    let mut invoice = match rows.next()? {
        Some(row) => invoice_row(session, row)?,
        None => return Err(OpsError::NotFound("supplier invoice")),
    };
    let mut statement = session.connection().prepare(
        "SELECT x.receipt_line_id,r.doc_number,p.sku,COALESCE(NULLIF(x.description,''),p.name),x.qty_base,p.qty_scale,u.symbol,
                x.amount_minor,n.unit_cost_minor,n.factor_num,n.factor_den
         FROM supplier_invoice_line x
         LEFT JOIN goods_receipt_line n ON n.business_id=x.business_id AND n.id=x.receipt_line_id
         LEFT JOIN goods_receipt r ON r.business_id=n.business_id AND r.id=n.receipt_id
         LEFT JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         LEFT JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE x.business_id=?1 AND x.invoice_id=?2 ORDER BY x.line_no",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let quantity: Option<i64> = row.get(4)?;
        let scale: Option<u32> = row.get(5)?;
        let cost: Option<i64> = row.get(8)?;
        let expected = match (quantity, scale, cost) {
            (Some(quantity), Some(scale), Some(cost)) => Some(format_money(
                amounts::line_amount(cost, quantity, row.get(9)?, row.get(10)?, scale)?,
                &invoice.currency,
            )?),
            _ => None,
        };
        invoice.lines.push(InvoiceLine {
            receipt_line_id: row.get(0)?,
            receipt_number: row.get(1)?,
            sku: row.get(2)?,
            description: row.get(3)?,
            quantity: quantity.zip(scale).map(|(q, s)| format_scaled(q, s)),
            base_unit: row.get(6)?,
            amount: format_money(row.get(7)?, &invoice.currency)?,
            expected_amount: expected,
        });
    }
    Ok(invoice)
}

fn invoice_json(invoice: &Invoice) -> serde_json::Value {
    json!({
        "number": invoice.number, "supplier": invoice.supplier_name, "supplierReference": invoice.supplier_reference,
        "invoiceDate": invoice.invoice_date, "dueDate": invoice.due_date,
        "total": format!("{} {}", invoice.currency, invoice.total),
        "lines": invoice.lines.iter().map(|l| json!({
            "delivery": l.receipt_number, "what": l.description, "quantity": l.quantity, "amount": l.amount,
        })).collect::<Vec<_>>(),
    })
}

struct Charge {
    receipt_line_id: Option<String>,
    description: String,
    qty_base: Option<i64>,
    amount: i64,
}

fn charges(session: &Session<'_>, input: &InvoiceInput) -> Result<Vec<Charge>> {
    if input.lines.is_empty() || input.lines.len() > 200 {
        return Err(OpsError::invalid("lines", "Add between 1 and 200 lines."));
    }
    let mut charges: Vec<Charge> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let amount = parse_money(&line.amount, &session.currency, "amount")?;
        let description = optional_text(
            line.description.as_deref().unwrap_or_default(),
            "description",
            "Description",
            160,
        )?;
        let Some(receipt_line) = line.receipt_line_id.as_deref().filter(|v| !v.is_empty()) else {
            if description.is_empty() {
                return Err(OpsError::invalid(
                    "description",
                    "Say what this charge is for, or choose the delivery it belongs to.",
                ));
            }
            charges.push(Charge {
                receipt_line_id: None,
                description,
                qty_base: None,
                amount,
            });
            continue;
        };
        let (name, scale, num, den, left): (String, u32, i64, i64, i64) = session
            .connection()
            .query_row(
                "SELECT p.name,p.qty_scale,n.factor_num,n.factor_den,
                        t.qty_base+t.damaged_base-t.returned_uninvoiced_base-t.invoiced_base
                 FROM goods_receipt_line_state t
                 JOIN goods_receipt_line n ON n.business_id=t.business_id AND n.id=t.receipt_line_id
                 JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
                 WHERE t.business_id=?1 AND t.receipt_line_id=?2 AND t.supplier_id=?3 AND t.branch_id=?4",
                params![session.business_id, receipt_line, input.supplier_id, input.branch_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()?
            .ok_or(OpsError::NotFound("delivery line"))?;
        if charges
            .iter()
            .any(|c| c.receipt_line_id.as_deref() == Some(receipt_line))
        {
            return Err(OpsError::invalid(
                "lines",
                format!("{name} is listed twice."),
            ));
        }
        let (num, den) = if line.in_base_units {
            (1, 1)
        } else {
            (num, den)
        };
        let quantity = amounts::to_base(
            line.quantity.as_deref().unwrap_or_default(),
            num,
            den,
            scale,
            "quantity",
        )?;
        if quantity == 0 || quantity > left {
            return Err(OpsError::invalid(
                "quantity",
                format!(
                    "{name}: {} was delivered and not invoiced yet.",
                    format_scaled(left, scale)
                ),
            ));
        }
        charges.push(Charge {
            receipt_line_id: Some(receipt_line.to_owned()),
            description,
            qty_base: Some(quantity),
            amount,
        });
    }
    Ok(charges)
}

/// Records what a supplier charged. It raises what is owed; it moves no stock or money.
pub fn record_invoice(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &InvoiceInput,
) -> Result<Invoice> {
    context::write(db, actor, "Record supplier invoice", |session| {
        session.require("supplier_invoice.record", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_invoice(session, &id);
        }
        require_branch(session, &input.branch_id)?;
        let terms = supplier_terms(session, &input.supplier_id)?;
        session.check_date("invoiceDate", &input.invoice_date)?;
        let due_date: Option<String> =
            match input.due_date.as_deref().filter(|d| !d.trim().is_empty()) {
                Some(due) => {
                    session.check_date("dueDate", due)?;
                    if due < input.invoice_date.as_str() {
                        return Err(OpsError::invalid(
                            "dueDate",
                            "The due date is before the invoice date.",
                        ));
                    }
                    Some(due.to_owned())
                }
                None => match terms {
                    Some(days) => session.connection().query_row(
                        "SELECT date(?1,'+'||?2||' day')",
                        params![input.invoice_date, days],
                        |row| row.get(0),
                    )?,
                    None => None,
                },
            };
        let reference = optional_text(
            input.supplier_reference.as_deref().unwrap_or_default(),
            "supplierReference",
            "Supplier reference",
            80,
        )?;
        if !reference.is_empty() && !input.allow_repeated_reference {
            let earlier: Option<String> = session
                .connection()
                .query_row(
                    "SELECT i.doc_number FROM supplier_invoice i WHERE i.business_id=?1 AND i.supplier_id=?2
                       AND lower(i.supplier_reference)=lower(?3) AND i.supplier_reference<>''
                       AND NOT EXISTS(SELECT 1 FROM supplier_invoice_reversal v WHERE v.business_id=i.business_id AND v.invoice_id=i.id)
                     LIMIT 1",
                    params![session.business_id, input.supplier_id, reference],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(number) = earlier {
                return Err(OpsError::conflict(format!(
                    "Reference {reference} is already recorded on {number}. Confirm that this is a different invoice."
                )));
            }
        }
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            500,
        )?;
        let lines = charges(session, input)?;
        let total = amounts::sum(lines.iter().map(|l| l.amount))?;
        if total == 0 {
            return Err(OpsError::invalid(
                "total",
                "The invoice total must be above zero.",
            ));
        }
        if parse_money(&input.total, &session.currency, "total")? != total {
            return Err(OpsError::invalid(
                "total",
                format!(
                    "The lines add up to {} {}, not the total entered.",
                    session.currency,
                    format_money(total, &session.currency)?
                ),
            ));
        }
        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO supplier_invoice(id,business_id,branch_id,device_id,supplier_id,doc_number,supplier_reference,
                 invoice_date,due_date,note,currency,total_minor,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![id, session.business_id, input.branch_id, session.device_id, input.supplier_id,
                next_number(session, "supplier_invoice", "is_opening=0", "BIL")?, reference, input.invoice_date, due_date, note,
                session.currency, total, session.user_id, session.now, session.today],
        )?;
        for (index, line) in lines.iter().enumerate() {
            session.connection().execute(
                "INSERT INTO supplier_invoice_line(id,business_id,invoice_id,line_no,receipt_line_id,description,qty_base,amount_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![new_id()?, session.business_id, id, index as i64 + 1, line.receipt_line_id, line.description,
                    line.qty_base, line.amount],
            )?;
        }
        let done = load_invoice(session, &id)?;
        session.audit(
            "supplier_invoice.recorded",
            "supplier_invoice",
            Some(&id),
            Some(&input.branch_id),
            Some(&note),
            None,
            Some(invoice_json(&done)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(done)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierOpeningInput {
    pub supplier_id: String,
    pub branch_id: String,
    pub amount: String,
    /// Since when it is owed. Today or earlier.
    pub owed_since: String,
    pub due_date: Option<String>,
    pub note: Option<String>,
}

/// Writes an opening debt inside the caller's transaction, which must have
/// checked the permission.
pub(crate) fn insert_opening(
    session: &Session<'_>,
    input: &SupplierOpeningInput,
) -> Result<String> {
    require_branch(session, &input.branch_id)?;
    supplier_terms(session, &input.supplier_id)?;
    let amount = parse_money(&input.amount, &session.currency, "amount")?;
    if amount == 0 {
        return Err(OpsError::invalid(
            "amount",
            "The amount must be above zero.",
        ));
    }
    let since = session.past_date("owedSince", &input.owed_since)?;
    let due = input
        .due_date
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    if let Some(due) = due {
        session.check_date("dueDate", due)?;
        if due < since.as_str() {
            return Err(OpsError::invalid(
                "dueDate",
                "The due date is before the debt began.",
            ));
        }
    }
    let note = optional_text(
        input.note.as_deref().unwrap_or_default(),
        "note",
        "Note",
        240,
    )?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO supplier_invoice(id,business_id,branch_id,device_id,supplier_id,doc_number,
             invoice_date,due_date,note,currency,total_minor,created_by,created_at,business_date,is_opening)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?7,1)",
        params![id, session.business_id, input.branch_id, session.device_id, input.supplier_id,
            next_number(session, "supplier_invoice", "is_opening=1", "OWD")?, since, due, note,
            session.currency, amount, session.user_id, session.now],
    )?;
    session.connection().execute(
        "INSERT INTO supplier_invoice_line(id,business_id,invoice_id,line_no,description,amount_minor)
         VALUES (?1,?2,?3,1,'Owed before using this program',?4)",
        params![new_id()?, session.business_id, id, amount],
    )?;
    let done = load_invoice(session, &id)?;
    session.audit(
        "supplier.opening_recorded",
        "supplier_invoice",
        Some(&id),
        Some(&input.branch_id),
        Some(&note),
        None,
        Some(invoice_json(&done)),
    )?;
    Ok(id)
}

/// Records what the business already owed a supplier. It is paid like any other
/// invoice, and no purchase report counts it as bought.
pub fn record_supplier_opening(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &SupplierOpeningInput,
) -> Result<Invoice> {
    context::write(db, actor, "Record opening debt", |session| {
        session.require("supplier_invoice.record", Scope::Branch(&input.branch_id))?;
        let id = match session.replay(request_id, input)? {
            Some(id) => id,
            None => {
                let id = insert_opening(session, input)?;
                session.remember(request_id, input, &id)?;
                id
            }
        };
        load_invoice(session, &id)
    })
}

/// Undoes an invoice recorded by mistake, while nothing has been settled on it.
pub fn reverse_invoice(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<Invoice> {
    context::write(db, actor, "Reverse supplier invoice", |session| {
        let before = load_invoice(session, id)?;
        session.require("supplier_invoice.reverse", Scope::Branch(&before.branch_id))?;
        let reason = text(reason, "reason", "Reason", 240)?;
        if before.payment_state == "reversed" {
            return Err(OpsError::conflict("This invoice is already reversed."));
        }
        if !before.can_reverse {
            return Err(OpsError::conflict(
                "Something was already paid or credited on this invoice. Reverse the payment first, or record a supplier credit.",
            ));
        }
        session.connection().execute(
            "INSERT INTO supplier_invoice_reversal(id,business_id,invoice_id,reason,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![new_id()?, session.business_id, id, reason, session.user_id, session.now, session.today],
        )?;
        session.audit(
            "supplier_invoice.reversed",
            "supplier_invoice",
            Some(id),
            Some(&before.branch_id),
            Some(&reason),
            Some(invoice_json(&before)),
            Some(json!({"status": "reversed"})),
        )?;
        load_invoice(session, id)
    })
}

/// Invoices without their lines, newest first. `status` may be `open` or `overdue`.
pub fn list_invoices(
    db: &Database,
    actor: &Actor,
    filter: &PurchaseFilter,
) -> Result<Page<Invoice>> {
    let extra = match filter.status.as_deref().filter(|s| !s.is_empty()) {
        None => "",
        Some("open") => "AND k.outstanding_minor>0",
        Some("overdue") => "AND k.outstanding_minor>0 AND i.due_date<date('now','localtime')",
        Some(_) => return Err(OpsError::invalid("status", "Unknown invoice status.")),
    };
    context::read(db, actor, |session| {
        page(
            session,
            filter,
            INVOICE_SELECT,
            ("i", "i.supplier_reference", extra),
            |row| invoice_row(session, row),
        )
    })
}

pub fn get_invoice(db: &Database, actor: &Actor, id: &str) -> Result<Invoice> {
    context::read(db, actor, |session| {
        let invoice = load_invoice(session, id)?;
        session.require("supplier.view", Scope::Branch(&invoice.branch_id))?;
        Ok(invoice)
    })
}

// Payments -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvoiceShare {
    pub invoice_id: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierPaymentInput {
    pub supplier_id: String,
    pub branch_id: String,
    pub amount: String,
    pub tender: Tender,
    pub note: Option<String>,
    /// Which invoices it settles. Leave out to settle the earliest due first.
    pub allocations: Option<Vec<InvoiceShare>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierAllocation {
    pub invoice_id: String,
    pub invoice_number: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierPayment {
    pub id: String,
    pub number: String,
    /// `out` to the supplier, `in` for money they paid back.
    pub direction: String,
    pub method: String,
    pub reference: String,
    pub note: String,
    pub amount: String,
    pub currency: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub branch_id: String,
    pub branch_name: String,
    pub business_date: String,
    pub created_by_name: String,
    pub is_reversed: bool,
    pub reversal_reason: Option<String>,
    pub reversed_by_name: Option<String>,
    /// Filled when one payment is opened.
    pub allocations: Vec<SupplierAllocation>,
    pub can_reverse: bool,
}

const PAYMENT_SELECT: &str = "
  SELECT p.id,p.doc_number,p.direction,p.method,p.reference,p.note,p.amount_minor,p.currency,p.supplier_id,s.name,
         p.branch_id,b.name,p.business_date,COALESCE(c.display_name,'Unknown'),v.id IS NOT NULL,v.reason,w.display_name
  FROM supplier_payment p
  JOIN supplier s ON s.business_id=p.business_id AND s.id=p.supplier_id
  JOIN branch b ON b.business_id=p.business_id AND b.id=p.branch_id
  LEFT JOIN app_user c ON c.business_id=p.business_id AND c.id=p.created_by
  LEFT JOIN supplier_payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id
  LEFT JOIN app_user w ON w.business_id=v.business_id AND w.id=v.created_by
  WHERE p.business_id=?1";

fn payment_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<SupplierPayment> {
    let (id, currency): (String, String) = (row.get(0)?, row.get(7)?);
    let mut allocations = Vec::new();
    let mut statement = session.connection().prepare_cached(
        "SELECT i.id,i.doc_number,a.amount_minor FROM supplier_allocation a
         JOIN supplier_invoice i ON i.business_id=a.business_id AND i.id=a.invoice_id
         WHERE a.business_id=?1 AND a.payment_id=?2 ORDER BY a.rowid",
    )?;
    let mut parts = statement.query(params![session.business_id, id])?;
    while let Some(part) = parts.next()? {
        allocations.push(SupplierAllocation {
            invoice_id: part.get(0)?,
            invoice_number: part.get(1)?,
            amount: format_money(part.get(2)?, &currency)?,
        });
    }
    let direction: String = row.get(2)?;
    let branch_id: String = row.get(10)?;
    let is_reversed: bool = row.get(14)?;
    Ok(SupplierPayment {
        id,
        number: row.get(1)?,
        method: row.get(3)?,
        reference: row.get(4)?,
        note: row.get(5)?,
        amount: format_money(row.get(6)?, &currency)?,
        supplier_id: row.get(8)?,
        supplier_name: row.get(9)?,
        branch_name: row.get(11)?,
        business_date: row.get(12)?,
        created_by_name: row.get(13)?,
        reversal_reason: row.get(15)?,
        reversed_by_name: row.get(16)?,
        allocations,
        can_reverse: direction == "out"
            && !is_reversed
            && session.allows("supplier_payment.reverse", Scope::Branch(&branch_id)),
        is_reversed,
        direction,
        branch_id,
        currency,
    })
}

fn load_payment(session: &Session<'_>, id: &str) -> Result<SupplierPayment> {
    let mut statement = session
        .connection()
        .prepare(&format!("{PAYMENT_SELECT} AND p.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => payment_row(session, row),
        None => Err(OpsError::NotFound("supplier payment")),
    }
}

fn payment_json(payment: &SupplierPayment) -> serde_json::Value {
    json!({
        "number": payment.number, "supplier": payment.supplier_name, "method": payment.method,
        "reference": payment.reference, "amount": format!("{} {}", payment.currency, payment.amount),
        "invoices": payment.allocations.iter()
            .map(|a| json!({"invoice": a.invoice_number, "amount": a.amount})).collect::<Vec<_>>(),
    })
}

struct NewSupplierPayment<'a> {
    supplier_id: &'a str,
    branch_id: &'a str,
    outgoing: bool,
    tender: &'a Tender,
    amount: i64,
    note: &'a str,
}

fn insert_payment(session: &Session<'_>, new: &NewSupplierPayment<'_>) -> Result<String> {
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
    let method = new.tender.method.as_str();
    if new.outgoing && !reference.is_empty() && !new.tender.allow_repeated_reference {
        let earlier: Option<String> = session
            .connection()
            .query_row(
                "SELECT p.doc_number FROM supplier_payment p WHERE p.business_id=?1 AND p.method=?2
                   AND lower(p.reference)=lower(?3) AND p.reference<>'' AND p.direction='out'
                   AND NOT EXISTS (SELECT 1 FROM supplier_payment_reversal v WHERE v.business_id=p.business_id AND v.payment_id=p.id)
                 LIMIT 1",
                params![session.business_id, method, reference],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(number) = earlier {
            return Err(OpsError::conflict(format!(
                "Reference {reference} is already recorded on {number}. Confirm that this is a different payment."
            )));
        }
    }
    let (direction, code) = if new.outgoing {
        ("out", "SPY")
    } else {
        ("in", "SRF")
    };
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO supplier_payment(id,business_id,branch_id,device_id,supplier_id,direction,doc_number,method,reference,
             note,currency,amount_minor,created_by,created_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![id, session.business_id, new.branch_id, session.device_id, new.supplier_id, direction,
            next_number(session, "supplier_payment", &format!("direction='{direction}'"), code)?, method, reference,
            new.note, session.currency, new.amount, session.user_id, session.now, session.today],
    )?;
    let (entry_type, change) = if new.outgoing {
        ("supplier_payment", -new.amount)
    } else {
        ("supplier_refund", new.amount)
    };
    money::post_payment(
        session,
        new.branch_id,
        new.tender,
        entry_type,
        change,
        "supplier_payment",
        &id,
    )?;
    Ok(id)
}

#[derive(Clone, Copy)]
enum From<'a> {
    Payment(&'a str),
    Credit(&'a str),
}
#[derive(Clone, Copy)]
enum To<'a> {
    Invoice(&'a str),
    Refund(&'a str),
}

fn allocate(session: &Session<'_>, from: From<'_>, to: To<'_>, amount: i64) -> Result<()> {
    let (payment, credit) = match from {
        From::Payment(id) => (Some(id), None),
        From::Credit(id) => (None, Some(id)),
    };
    let (invoice, refund) = match to {
        To::Invoice(id) => (Some(id), None),
        To::Refund(id) => (None, Some(id)),
    };
    session.connection().execute(
        "INSERT INTO supplier_allocation(id,business_id,payment_id,credit_id,invoice_id,refund_payment_id,amount_minor,created_by,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![new_id()?, session.business_id, payment, credit, invoice, refund, amount, session.user_id, session.now],
    )?;
    Ok(())
}

/// `(invoice id, number, outstanding)`, earliest due first.
fn open_invoices(
    session: &Session<'_>,
    supplier_id: &str,
    branch_id: &str,
) -> Result<Vec<(String, String, i64)>> {
    let mut statement = session.connection().prepare(
        "SELECT i.id,i.doc_number,k.outstanding_minor FROM supplier_invoice_balance k
         JOIN supplier_invoice i ON i.business_id=k.business_id AND i.id=k.invoice_id
         WHERE k.business_id=?1 AND k.supplier_id=?2 AND k.branch_id=?3 AND k.outstanding_minor>0
         ORDER BY COALESCE(i.due_date,i.invoice_date),i.created_at,i.doc_number",
    )?;
    let rows = statement.query_map(
        params![session.business_id, supplier_id, branch_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Records money paid to a supplier against one or more unpaid invoices. More
/// than is owed is refused rather than held.
pub fn pay_supplier(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &SupplierPaymentInput,
) -> Result<SupplierPayment> {
    context::write(db, actor, "Pay supplier", |session| {
        session.require("supplier_payment.record", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_payment(session, &id);
        }
        supplier_terms(session, &input.supplier_id)?;
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        let note = optional_text(
            input.note.as_deref().unwrap_or_default(),
            "note",
            "Note",
            240,
        )?;
        let owed = open_invoices(session, &input.supplier_id, &input.branch_id)?;
        let total_owed = amounts::sum(owed.iter().map(|o| o.2))?;
        if amount > total_owed {
            return Err(OpsError::invalid(
                "amount",
                format!(
                    "This branch owes the supplier {} {}.",
                    session.currency,
                    format_money(total_owed, &session.currency)?
                ),
            ));
        }
        let parts: Vec<(String, i64)> = match &input.allocations {
            Some(chosen) if !chosen.is_empty() => {
                let mut parts: Vec<(String, i64)> = Vec::with_capacity(chosen.len());
                for part in chosen {
                    let (id, number, open) = owed
                        .iter()
                        .find(|o| o.0 == part.invoice_id)
                        .ok_or(OpsError::NotFound("unpaid invoice"))?;
                    if parts.iter().any(|p| p.0 == *id) {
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
                    parts.push((id.clone(), value));
                }
                if amounts::sum(parts.iter().map(|p| p.1))? != amount {
                    return Err(OpsError::invalid(
                        "allocations",
                        "The amounts per invoice must add up to the payment.",
                    ));
                }
                parts
            }
            _ => {
                let mut left = amount;
                owed.iter()
                    .map_while(|(id, _, open)| {
                        let part = left.min(*open);
                        left -= part;
                        (part > 0).then(|| (id.clone(), part))
                    })
                    .collect()
            }
        };
        let id = insert_payment(
            session,
            &NewSupplierPayment {
                supplier_id: &input.supplier_id,
                branch_id: &input.branch_id,
                outgoing: true,
                tender: &input.tender,
                amount,
                note: &note,
            },
        )?;
        for (invoice, part) in &parts {
            allocate(session, From::Payment(&id), To::Invoice(invoice), *part)?;
        }
        let payment = load_payment(session, &id)?;
        session.audit(
            "supplier_payment.recorded",
            "supplier_payment",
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

/// Undoes a payment recorded by mistake. The payment stays; its invoices are owed again.
pub fn reverse_supplier_payment(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<SupplierPayment> {
    context::write(db, actor, "Reverse supplier payment", |session| {
        let before = load_payment(session, id)?;
        session.require("supplier_payment.reverse", Scope::Branch(&before.branch_id))?;
        let reason = text(reason, "reason", "Reason", 240)?;
        if before.direction != "out" {
            return Err(OpsError::conflict(
                "Money back from a supplier cannot be reversed.",
            ));
        }
        if before.is_reversed {
            return Err(OpsError::conflict("This payment is already reversed."));
        }
        session.connection().execute(
            "INSERT INTO supplier_payment_reversal(id,business_id,payment_id,reason,created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![new_id()?, session.business_id, id, reason, session.user_id, session.now, session.today],
        )?;
        money::reverse_source(session, "supplier_payment", id)?;
        session.audit(
            "supplier_payment.reversed",
            "supplier_payment",
            Some(id),
            Some(&before.branch_id),
            Some(&reason),
            Some(payment_json(&before)),
            Some(json!({"status": "reversed"})),
        )?;
        load_payment(session, id)
    })
}

/// Payments without their invoices, newest first.
pub fn list_supplier_payments(
    db: &Database,
    actor: &Actor,
    filter: &PurchaseFilter,
) -> Result<Page<SupplierPayment>> {
    context::read(db, actor, |session| {
        page(
            session,
            filter,
            PAYMENT_SELECT,
            ("p", "p.reference", ""),
            |row| payment_row(session, row),
        )
    })
}

pub fn get_supplier_payment(db: &Database, actor: &Actor, id: &str) -> Result<SupplierPayment> {
    context::read(db, actor, |session| {
        let payment = load_payment(session, id)?;
        session.require("supplier.view", Scope::Branch(&payment.branch_id))?;
        Ok(payment)
    })
}

// Credits -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierCredit {
    pub id: String,
    pub number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub branch_id: String,
    pub branch_name: String,
    pub supplier_reference: String,
    pub reason: String,
    pub currency: String,
    pub amount: String,
    pub available: String,
    pub return_number: Option<String>,
    pub business_date: String,
    pub created_by_name: String,
}

const CREDIT_SELECT: &str = "
  SELECT c.id,c.doc_number,c.supplier_id,s.name,c.branch_id,b.name,c.supplier_reference,c.reason,c.amount_minor,
         k.available_minor,r.doc_number,c.business_date,COALESCE(u.display_name,'Unknown')
  FROM supplier_credit c
  JOIN supplier s ON s.business_id=c.business_id AND s.id=c.supplier_id
  JOIN branch b ON b.business_id=c.business_id AND b.id=c.branch_id
  JOIN supplier_credit_balance k ON k.business_id=c.business_id AND k.credit_id=c.id
  LEFT JOIN supplier_return r ON r.business_id=c.business_id AND r.id=c.supplier_return_id
  LEFT JOIN app_user u ON u.business_id=c.business_id AND u.id=c.created_by
  WHERE c.business_id=?1";

fn credit_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<SupplierCredit> {
    Ok(SupplierCredit {
        id: row.get(0)?,
        number: row.get(1)?,
        supplier_id: row.get(2)?,
        supplier_name: row.get(3)?,
        branch_id: row.get(4)?,
        branch_name: row.get(5)?,
        supplier_reference: row.get(6)?,
        reason: row.get(7)?,
        currency: session.currency.clone(),
        amount: format_money(row.get(8)?, &session.currency)?,
        available: format_money(row.get(9)?, &session.currency)?,
        return_number: row.get(10)?,
        business_date: row.get(11)?,
        created_by_name: row.get(12)?,
    })
}

fn load_credit(session: &Session<'_>, id: &str) -> Result<SupplierCredit> {
    let mut statement = session
        .connection()
        .prepare(&format!("{CREDIT_SELECT} AND c.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => credit_row(session, row),
        None => Err(OpsError::NotFound("supplier credit")),
    }
}

struct NewCredit<'a> {
    supplier_id: &'a str,
    branch_id: &'a str,
    return_id: Option<&'a str>,
    reference: &'a str,
    reason: &'a str,
    amount: i64,
}

fn insert_credit(session: &Session<'_>, new: &NewCredit<'_>) -> Result<String> {
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO supplier_credit(id,business_id,branch_id,device_id,supplier_id,supplier_return_id,doc_number,
             supplier_reference,reason,amount_minor,created_by,created_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![id, session.business_id, new.branch_id, session.device_id, new.supplier_id, new.return_id,
            next_number(session, "supplier_credit", "1=1", "SCR")?, new.reference, new.reason, new.amount,
            session.user_id, session.now, session.today],
    )?;
    Ok(id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreditInput {
    pub supplier_id: String,
    pub branch_id: String,
    pub amount: String,
    /// The number on the supplier's credit paper.
    pub supplier_reference: Option<String>,
    pub reason: String,
}

/// Records a reduction the supplier agreed to that no returned goods explain,
/// such as a corrected price.
pub fn record_supplier_credit(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &CreditInput,
) -> Result<SupplierCredit> {
    context::write(db, actor, "Record supplier credit", |session| {
        session.require("supplier_invoice.record", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_credit(session, &id);
        }
        require_branch(session, &input.branch_id)?;
        supplier_terms(session, &input.supplier_id)?;
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        if amount == 0 {
            return Err(OpsError::invalid(
                "amount",
                "The amount must be above zero.",
            ));
        }
        let reason = text(&input.reason, "reason", "Reason", 240)?;
        let reference = optional_text(
            input.supplier_reference.as_deref().unwrap_or_default(),
            "supplierReference",
            "Supplier reference",
            80,
        )?;
        let id = insert_credit(
            session,
            &NewCredit {
                supplier_id: &input.supplier_id,
                branch_id: &input.branch_id,
                return_id: None,
                reference: &reference,
                reason: &reason,
                amount,
            },
        )?;
        let credit = load_credit(session, &id)?;
        session.audit(
            "supplier_credit.recorded",
            "supplier_credit",
            Some(&id),
            Some(&input.branch_id),
            Some(&reason),
            None,
            Some(json!({"number": credit.number, "supplier": credit.supplier_name, "amount": format!("{} {}", credit.currency, credit.amount)})),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(credit)
    })
}

/// Uses a supplier's credit at one branch, oldest first. All or nothing.
fn use_credit(
    session: &Session<'_>,
    supplier_id: &str,
    branch_id: &str,
    to: To<'_>,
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
            "SELECT credit_id,available_minor FROM supplier_credit_balance
             WHERE business_id=?1 AND supplier_id=?2 AND branch_id=?3 AND available_minor>0 ORDER BY created_at,credit_id",
        )?;
        let rows = statement.query_map(
            params![session.business_id, supplier_id, branch_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let available = amounts::sum(credits.iter().map(|c| c.1))?;
    if amount > available {
        return Err(OpsError::invalid(
            "amount",
            format!(
                "The supplier's unused credit here is {} {}.",
                session.currency,
                format_money(available, &session.currency)?
            ),
        ));
    }
    let mut left = amount;
    for (credit, available) in credits {
        let part = left.min(available);
        if part == 0 {
            break;
        }
        allocate(session, From::Credit(&credit), to, part)?;
        left -= part;
    }
    Ok(())
}

/// Settles part or all of an invoice with credit the supplier owes at that branch.
pub fn apply_supplier_credit(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &InvoiceShare,
) -> Result<Invoice> {
    context::write(db, actor, "Use supplier credit", |session| {
        let invoice = load_invoice(session, &input.invoice_id)?;
        session.require("supplier_payment.record", Scope::Branch(&invoice.branch_id))?;
        if session.replay(request_id, input)?.is_some() {
            return Ok(invoice);
        }
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        if amount > parse_money(&invoice.outstanding, &session.currency, "amount")? {
            return Err(OpsError::invalid(
                "amount",
                format!(
                    "{} has {} {} unpaid.",
                    invoice.number, session.currency, invoice.outstanding
                ),
            ));
        }
        use_credit(
            session,
            &invoice.supplier_id,
            &invoice.branch_id,
            To::Invoice(&invoice.id),
            amount,
        )?;
        session.audit(
            "supplier_credit.applied",
            "supplier_invoice",
            Some(&invoice.id),
            Some(&invoice.branch_id),
            None,
            None,
            Some(json!({"invoice": invoice.number, "amount": format!("{} {}", session.currency, format_money(amount, &session.currency)?)})),
        )?;
        session.remember(request_id, input, &invoice.id)?;
        load_invoice(session, &invoice.id)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierRefundInput {
    pub supplier_id: String,
    pub branch_id: String,
    pub amount: String,
    pub tender: Tender,
    pub reason: String,
}

/// Records money a supplier paid back against credit they owed.
pub fn receive_supplier_refund(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &SupplierRefundInput,
) -> Result<SupplierPayment> {
    context::write(db, actor, "Receive money back from supplier", |session| {
        session.require("supplier_payment.record", Scope::Branch(&input.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_payment(session, &id);
        }
        supplier_terms(session, &input.supplier_id)?;
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        let reason = text(&input.reason, "reason", "Reason", 240)?;
        let id = insert_payment(
            session,
            &NewSupplierPayment {
                supplier_id: &input.supplier_id,
                branch_id: &input.branch_id,
                outgoing: false,
                tender: &input.tender,
                amount,
                note: &reason,
            },
        )?;
        use_credit(
            session,
            &input.supplier_id,
            &input.branch_id,
            To::Refund(&id),
            amount,
        )?;
        let payment = load_payment(session, &id)?;
        session.audit(
            "supplier_payment.refund_received",
            "supplier_payment",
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

/// Credits, newest first. `status` may be `open` for those with something left.
pub fn list_supplier_credits(
    db: &Database,
    actor: &Actor,
    filter: &PurchaseFilter,
) -> Result<Page<SupplierCredit>> {
    let extra = match filter.status.as_deref() {
        Some("open") => "AND k.available_minor>0",
        _ => "",
    };
    context::read(db, actor, |session| {
        page(
            session,
            filter,
            CREDIT_SELECT,
            ("c", "c.supplier_reference", extra),
            |row| credit_row(session, row),
        )
    })
}

// Goods sent back ---------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierReturnLineInput {
    pub receipt_line_id: String,
    pub quantity: String,
    /// The quantity is in the base unit instead of the unit delivered.
    #[serde(default)]
    pub in_base_units: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierReturnInput {
    pub receipt_id: String,
    pub reason: String,
    pub lines: Vec<SupplierReturnLineInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierReturnLine {
    pub receipt_line_id: String,
    pub sku: String,
    pub product_name: String,
    pub quantity: String,
    pub base_unit: String,
    /// Never invoiced, so it lowers what the supplier may still charge.
    pub not_invoiced: String,
    /// Value of the invoiced part.
    pub credit: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierReturn {
    pub id: String,
    pub number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub receipt_id: String,
    pub receipt_number: String,
    pub branch_id: String,
    pub reason: String,
    pub business_date: String,
    pub created_by_name: String,
    pub currency: String,
    pub credit_total: String,
    pub credit_number: Option<String>,
    pub lines: Vec<SupplierReturnLine>,
}

struct Going {
    receipt_line_id: String,
    product_id: String,
    entered: String,
    qty_base: i64,
    uninvoiced: i64,
    credit: i64,
}

fn going_back(session: &Session<'_>, input: &SupplierReturnInput) -> Result<Vec<Going>> {
    let mut lines: Vec<Going> = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        struct State {
            product_id: String,
            name: String,
            scale: u32,
            factor: (i64, i64),
            accepted: i64,
            invoiced: i64,
            invoiced_minor: i64,
            returned: i64,
            returned_uninvoiced: i64,
            credited: i64,
        }
        let state = session
            .connection()
            .query_row(
                "SELECT n.product_id,p.name,p.qty_scale,n.factor_num,n.factor_den,t.qty_base,t.invoiced_base,t.invoiced_minor,
                        t.returned_base,t.returned_uninvoiced_base,t.credited_minor
                 FROM goods_receipt_line_state t
                 JOIN goods_receipt_line n ON n.business_id=t.business_id AND n.id=t.receipt_line_id
                 JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
                 WHERE t.business_id=?1 AND t.receipt_id=?2 AND t.receipt_line_id=?3",
                params![session.business_id, input.receipt_id, line.receipt_line_id],
                |row| {
                    Ok(State {
                        product_id: row.get(0)?,
                        name: row.get(1)?,
                        scale: row.get(2)?,
                        factor: (row.get(3)?, row.get(4)?),
                        accepted: row.get(5)?,
                        invoiced: row.get(6)?,
                        invoiced_minor: row.get(7)?,
                        returned: row.get(8)?,
                        returned_uninvoiced: row.get(9)?,
                        credited: row.get(10)?,
                    })
                },
            )
            .optional()?
            .ok_or(OpsError::NotFound("delivery line"))?;
        if lines
            .iter()
            .any(|l| l.receipt_line_id == line.receipt_line_id)
        {
            return Err(OpsError::invalid(
                "lines",
                format!("{} is listed twice.", state.name),
            ));
        }
        let (num, den) = if line.in_base_units {
            (1, 1)
        } else {
            state.factor
        };
        let quantity = amounts::to_base(&line.quantity, num, den, state.scale, "quantity")?;
        let left = state.accepted - state.returned;
        if quantity == 0 || quantity > left {
            return Err(OpsError::invalid(
                "quantity",
                format!(
                    "{}: only {} can still be sent back.",
                    state.name,
                    format_scaled(left, state.scale)
                ),
            ));
        }
        // Goods nobody charged for go back first, without any credit.
        let uninvoiced =
            (state.accepted - state.invoiced - state.returned_uninvoiced).clamp(0, quantity);
        let charged_before = state.returned - state.returned_uninvoiced;
        let credit = if quantity > uninvoiced {
            let share = amounts::share_of(
                state.invoiced_minor,
                (charged_before + quantity - uninvoiced).min(state.invoiced),
                state.invoiced,
            )?;
            (share - state.credited).max(0)
        } else {
            0
        };
        lines.push(Going {
            receipt_line_id: line.receipt_line_id.clone(),
            product_id: state.product_id,
            entered: line.quantity.trim().to_owned(),
            qty_base: quantity,
            uninvoiced,
            credit,
        });
    }
    if lines.is_empty() {
        return Err(OpsError::invalid(
            "lines",
            "Enter at least one quantity to send back.",
        ));
    }
    Ok(lines)
}

fn load_return(session: &Session<'_>, id: &str) -> Result<SupplierReturn> {
    let mut done = session
        .connection()
        .query_row(
            "SELECT t.id,t.doc_number,t.supplier_id,s.name,t.receipt_id,r.doc_number,t.branch_id,t.reason,t.business_date,
                    COALESCE(u.display_name,'Unknown'),c.doc_number,COALESCE(c.amount_minor,0)
             FROM supplier_return t
             JOIN supplier s ON s.business_id=t.business_id AND s.id=t.supplier_id
             JOIN goods_receipt r ON r.business_id=t.business_id AND r.id=t.receipt_id
             LEFT JOIN supplier_credit c ON c.business_id=t.business_id AND c.supplier_return_id=t.id
             LEFT JOIN app_user u ON u.business_id=t.business_id AND u.id=t.created_by
             WHERE t.business_id=?1 AND t.id=?2",
            params![session.business_id, id],
            |row| {
                Ok((
                    SupplierReturn {
                        id: row.get(0)?,
                        number: row.get(1)?,
                        supplier_id: row.get(2)?,
                        supplier_name: row.get(3)?,
                        receipt_id: row.get(4)?,
                        receipt_number: row.get(5)?,
                        branch_id: row.get(6)?,
                        reason: row.get(7)?,
                        business_date: row.get(8)?,
                        created_by_name: row.get(9)?,
                        currency: session.currency.clone(),
                        credit_total: String::new(),
                        credit_number: row.get(10)?,
                        lines: Vec::new(),
                    },
                    row.get::<_, i64>(11)?,
                ))
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("supplier return"))
        .and_then(|(mut done, credit)| {
            done.credit_total = format_money(credit, &session.currency)?;
            Ok(done)
        })?;
    let mut statement = session.connection().prepare(
        "SELECT x.receipt_line_id,p.sku,p.name,x.qty_base,p.qty_scale,u.symbol,x.uninvoiced_base,x.credit_minor
         FROM supplier_return_line x
         JOIN goods_receipt_line n ON n.business_id=x.business_id AND n.id=x.receipt_line_id
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE x.business_id=?1 AND x.return_id=?2 ORDER BY x.rowid",
    )?;
    let mut rows = statement.query(params![session.business_id, id])?;
    while let Some(row) = rows.next()? {
        let scale: u32 = row.get(4)?;
        done.lines.push(SupplierReturnLine {
            receipt_line_id: row.get(0)?,
            sku: row.get(1)?,
            product_name: row.get(2)?,
            quantity: format_scaled(row.get(3)?, scale),
            base_unit: row.get(5)?,
            not_invoiced: format_scaled(row.get(6)?, scale),
            credit: format_money(row.get(7)?, &session.currency)?,
        });
    }
    Ok(done)
}

/// Sends goods back from where they were received. The invoiced part becomes a
/// credit that first lowers the invoices of the same delivery.
pub fn return_to_supplier(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &SupplierReturnInput,
) -> Result<SupplierReturn> {
    context::write(db, actor, "Return goods to supplier", |session| {
        let receipt = crate::purchasing::load_receipt(session, &input.receipt_id)?;
        session.require("supplier_return.create", Scope::Branch(&receipt.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return load_return(session, &id);
        }
        if receipt.is_reversed {
            return Err(OpsError::conflict("This delivery was reversed."));
        }
        let reason = text(&input.reason, "reason", "Reason", 240)?;
        let lines = going_back(session, input)?;
        let credit_total = amounts::sum(lines.iter().map(|l| l.credit))?;
        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO supplier_return(id,business_id,branch_id,device_id,supplier_id,receipt_id,doc_number,reason,
                 created_by,created_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![id, session.business_id, receipt.branch_id, session.device_id, receipt.supplier_id, receipt.id,
                next_number(session, "supplier_return", "1=1", "SRT")?, reason, session.user_id, session.now, session.today],
        )?;
        for line in &lines {
            let line_id = new_id()?;
            session.connection().execute(
                "INSERT INTO supplier_return_line(id,business_id,return_id,receipt_line_id,entered_qty,qty_base,uninvoiced_base,credit_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![line_id, session.business_id, id, line.receipt_line_id, line.entered, line.qty_base,
                    line.uninvoiced, line.credit],
            )?;
            stock::post_supplier_return(
                session,
                &receipt.location_id,
                &line.product_id,
                line.qty_base,
                &id,
                &line_id,
            )?;
        }
        if credit_total > 0 {
            let credit = insert_credit(
                session,
                &NewCredit {
                    supplier_id: &receipt.supplier_id,
                    branch_id: &receipt.branch_id,
                    return_id: Some(&id),
                    reference: "",
                    reason: &reason,
                    amount: credit_total,
                },
            )?;
            let invoices: Vec<(String, i64)> = {
                let mut statement = session.connection().prepare(
                    "SELECT k.invoice_id,k.outstanding_minor FROM supplier_invoice_balance k
                     JOIN supplier_invoice i ON i.business_id=k.business_id AND i.id=k.invoice_id
                     WHERE k.business_id=?1 AND k.outstanding_minor>0 AND EXISTS(
                       SELECT 1 FROM supplier_invoice_line x JOIN goods_receipt_line n ON n.business_id=x.business_id AND n.id=x.receipt_line_id
                       WHERE x.business_id=k.business_id AND x.invoice_id=k.invoice_id AND n.receipt_id=?2)
                     ORDER BY i.created_at,i.doc_number",
                )?;
                let rows = statement
                    .query_map(params![session.business_id, receipt.id], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let mut left = credit_total;
            for (invoice, open) in invoices {
                let part = left.min(open);
                if part == 0 {
                    break;
                }
                allocate(session, From::Credit(&credit), To::Invoice(&invoice), part)?;
                left -= part;
            }
        }
        let done = load_return(session, &id)?;
        session.audit(
            "supplier_return.posted",
            "supplier_return",
            Some(&id),
            Some(&receipt.branch_id),
            Some(&reason),
            None,
            Some(json!({
                "number": done.number, "delivery": done.receipt_number, "supplier": done.supplier_name,
                "credit": format!("{} {}", done.currency, done.credit_total),
                "lines": done.lines.iter().map(|l| json!({
                    "sku": l.sku, "quantity": format!("{} {}", l.quantity, l.base_unit), "credit": l.credit,
                })).collect::<Vec<_>>(),
            })),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(done)
    })
}

pub fn get_supplier_return(db: &Database, actor: &Actor, id: &str) -> Result<SupplierReturn> {
    context::read(db, actor, |session| {
        let done = load_return(session, id)?;
        session.require("supplier.view", Scope::Branch(&done.branch_id))?;
        Ok(done)
    })
}

/// Returns to suppliers, without their lines, newest first.
pub fn list_supplier_returns(
    db: &Database,
    actor: &Actor,
    filter: &PurchaseFilter,
) -> Result<Page<SupplierReturn>> {
    context::read(db, actor, |session| {
        let ids = page(
            session,
            filter,
            "SELECT t.id FROM supplier_return t JOIN supplier s ON s.business_id=t.business_id AND s.id=t.supplier_id WHERE t.business_id=?1",
            ("t", "t.reason", ""),
            |row| Ok(row.get::<_, String>(0)?),
        )?;
        Ok(Page {
            has_more: ids.has_more,
            items: ids
                .items
                .iter()
                .map(|id| load_return(session, id))
                .collect::<Result<_>>()?,
        })
    })
}
