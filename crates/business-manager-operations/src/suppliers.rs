//! Suppliers, their contacts, what the business owes them and their statements.
//!
//! Balances are derived from invoices, payments and credits every time. A branch
//! user sees only the amounts of their own branches.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::format_money;
use crate::context::{self, Scope, Session, check_version, new_id, optional_text, text};
use crate::{OpsError, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub position: String,
    pub phone: String,
    pub email: String,
    pub is_active: bool,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub tax_number: String,
    /// Where they ask to be paid. Empty unless the user may pay or manage suppliers.
    pub payment_details: String,
    pub payment_terms_days: Option<i64>,
    pub note: String,
    pub is_active: bool,
    pub version: i64,
    /// Unpaid on invoices.
    pub owed: String,
    /// Credit from the supplier that has not been used or paid back.
    pub credit: String,
    /// `owed - credit`; negative when the supplier owes the business.
    pub balance: String,
    /// Filled when one supplier is opened.
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierInput {
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub tax_number: Option<String>,
    pub payment_details: Option<String>,
    pub payment_terms_days: Option<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContactInput {
    pub name: String,
    pub position: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupplierFilter {
    pub search: Option<String>,
    /// `active`, `inactive` or anything else for all.
    pub status: Option<String>,
    #[serde(default)]
    pub owing_only: bool,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierPage {
    pub items: Vec<Supplier>,
    pub has_more: bool,
}

const COLUMNS: &str = "
  SELECT s.id,s.name,s.phone,s.email,s.address,s.tax_number,s.payment_details,s.payment_terms_days,s.note,
    s.is_active,s.version,
    COALESCE((SELECT sum(b.outstanding_minor) FROM supplier_invoice_balance b WHERE b.business_id=s.business_id
      AND b.supplier_id=s.id AND (?2 OR b.branch_id IN (SELECT value FROM json_each(?3)))),0) AS owed,
    COALESCE((SELECT sum(k.available_minor) FROM supplier_credit_balance k WHERE k.business_id=s.business_id
      AND k.supplier_id=s.id AND (?2 OR k.branch_id IN (SELECT value FROM json_each(?3)))),0) AS credit
  FROM supplier s WHERE s.business_id=?1";

struct Raw(Supplier, i64, i64);

fn raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw(
        Supplier {
            id: row.get(0)?,
            name: row.get(1)?,
            phone: row.get(2)?,
            email: row.get(3)?,
            address: row.get(4)?,
            tax_number: row.get(5)?,
            payment_details: row.get(6)?,
            payment_terms_days: row.get(7)?,
            note: row.get(8)?,
            is_active: row.get(9)?,
            version: row.get(10)?,
            owed: String::new(),
            credit: String::new(),
            balance: String::new(),
            contacts: Vec::new(),
        },
        row.get(11)?,
        row.get(12)?,
    ))
}

fn finish(session: &Session<'_>, Raw(mut supplier, owed, credit): Raw) -> Result<Supplier> {
    let money = |minor| format_money(minor, &session.currency);
    supplier.owed = money(owed)?;
    supplier.credit = money(credit)?;
    supplier.balance = money(owed - credit)?;
    if !session.allows("supplier.manage", Scope::Any)
        && !session.allows("supplier_payment.record", Scope::Any)
    {
        supplier.payment_details.clear();
    }
    Ok(supplier)
}

fn load(session: &Session<'_>, id: &str) -> Result<Supplier> {
    let (all, branches) = session.branches_with(&["supplier.view"]);
    let found = session
        .connection()
        .query_row(
            &format!("{COLUMNS} AND s.id=?4"),
            params![session.business_id, all, branches, id],
            raw,
        )
        .optional()?
        .ok_or(OpsError::NotFound("supplier"))?;
    let mut supplier = finish(session, found)?;
    let mut statement = session.connection().prepare(
        "SELECT id,name,position,phone,email,is_active,version FROM supplier_contact
         WHERE business_id=?1 AND supplier_id=?2 ORDER BY is_active DESC,lower(name),id",
    )?;
    supplier.contacts = statement
        .query_map(params![session.business_id, id], |row| {
            Ok(Contact {
                id: row.get(0)?,
                name: row.get(1)?,
                position: row.get(2)?,
                phone: row.get(3)?,
                email: row.get(4)?,
                is_active: row.get(5)?,
                version: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(supplier)
}

/// A supplier that can still be ordered from: `(name, payment terms in days)`.
pub(crate) fn active_supplier(session: &Session<'_>, id: &str) -> Result<(String, Option<i64>)> {
    let (name, terms, active): (String, Option<i64>, bool) = session
        .connection()
        .query_row(
            "SELECT name,payment_terms_days,is_active FROM supplier WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(OpsError::NotFound("supplier"))?;
    if active {
        Ok((name, terms))
    } else {
        Err(OpsError::conflict(format!("{name} is inactive.")))
    }
}

pub fn list_suppliers(
    db: &Database,
    actor: &Actor,
    filter: &SupplierFilter,
) -> Result<SupplierPage> {
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    let search = context::search_term(filter.search.as_deref());
    let status = match filter.status.as_deref() {
        Some("active") => Some(true),
        Some("inactive") => Some(false),
        _ => None,
    };
    context::read(db, actor, |session| {
        session.require("supplier.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["supplier.view"]);
        let mut statement = session.connection().prepare(&format!(
            "SELECT * FROM ({COLUMNS}
               AND (?4 IS NULL OR instr(lower(s.name),?4)>0 OR instr(lower(s.phone),?4)>0)
               AND (?5 IS NULL OR s.is_active=?5))
             WHERE NOT ?6 OR owed>0
             ORDER BY lower(name),id LIMIT ?7 OFFSET ?8"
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
        Ok(SupplierPage {
            items: rows
                .into_iter()
                .map(|r| finish(session, r))
                .collect::<Result<_>>()?,
            has_more,
        })
    })
}

pub fn get_supplier(db: &Database, actor: &Actor, id: &str) -> Result<Supplier> {
    context::read(db, actor, |session| {
        session.require("supplier.view", Scope::Any)?;
        load(session, id)
    })
}

fn details(s: &Supplier) -> serde_json::Value {
    json!({
        "name": s.name, "phone": s.phone, "email": s.email, "address": s.address,
        "taxNumber": s.tax_number, "paymentDetails": s.payment_details,
        "paymentTermsDays": s.payment_terms_days, "note": s.note,
    })
}

/// Adds a supplier (`existing` is `None`) or replaces its details.
pub(crate) fn save(
    session: &Session<'_>,
    existing: Option<(&str, i64)>,
    input: &SupplierInput,
) -> Result<Supplier> {
    session.require("supplier.manage", Scope::Business)?;
    let before = existing.map(|(id, _)| load(session, id)).transpose()?;
    if let (Some(before), Some((_, version))) = (&before, existing) {
        check_version(version, before.version)?;
    }
    let field = |value: &Option<String>, field, label, max| {
        optional_text(value.as_deref().unwrap_or_default(), field, label, max)
    };
    let name = text(&input.name, "name", "Supplier name", 160)?;
    let phone = field(&input.phone, "phone", "Phone", 40)?;
    let email = field(&input.email, "email", "Email", 254)?;
    let address = field(&input.address, "address", "Address", 240)?;
    let tax_number = field(&input.tax_number, "taxNumber", "Tax number", 40)?;
    let payment_details = field(
        &input.payment_details,
        "paymentDetails",
        "Payment details",
        240,
    )?;
    let note = field(&input.note, "note", "Note", 500)?;
    if input
        .payment_terms_days
        .is_some_and(|d| !(0..=365).contains(&d))
    {
        return Err(OpsError::invalid(
            "paymentTermsDays",
            "Payment terms are between 0 and 365 days.",
        ));
    }
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM supplier WHERE business_id=?1 AND lower(name)=lower(?2) AND phone=?3 AND id IS NOT ?4)",
        params![session.business_id, name, phone, existing.map(|e| e.0)],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict(
            "A supplier with this name and phone already exists.",
        ));
    }
    let id = existing.map_or_else(new_id, |(id, _)| Ok(id.to_owned()))?;
    session.connection().execute(
        "INSERT INTO supplier(id,business_id,name,phone,email,address,tax_number,payment_details,payment_terms_days,note,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
         ON CONFLICT(business_id,id) DO UPDATE SET name=?3,phone=?4,email=?5,address=?6,tax_number=?7,
             payment_details=?8,payment_terms_days=?9,note=?10,version=version+1,updated_at=?11",
        params![id, session.business_id, name, phone, email, address, tax_number, payment_details,
            input.payment_terms_days, note, session.now],
    )?;
    let after = load(session, &id)?;
    session.audit(
        if before.is_some() {
            "supplier.updated"
        } else {
            "supplier.created"
        },
        "supplier",
        Some(&id),
        None,
        None,
        before.as_ref().map(details),
        Some(details(&after)),
    )?;
    Ok(after)
}

pub fn create_supplier(
    db: &mut Database,
    actor: &Actor,
    input: &SupplierInput,
) -> Result<Supplier> {
    context::write(db, actor, "Add supplier", |session| {
        save(session, None, input)
    })
}

pub fn update_supplier(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    input: &SupplierInput,
) -> Result<Supplier> {
    context::write(db, actor, "Edit supplier", |session| {
        save(session, Some((id, version)), input)
    })
}

/// An inactive supplier cannot be ordered from, but can still be paid.
pub fn set_supplier_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<Supplier> {
    context::write(db, actor, "Change supplier status", |session| {
        session.require("supplier.manage", Scope::Business)?;
        let before = load(session, id)?;
        check_version(version, before.version)?;
        if before.is_active == active {
            return Ok(before);
        }
        session.connection().execute(
            "UPDATE supplier SET is_active=?3,version=version+1,updated_at=?4 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, active, session.now],
        )?;
        session.audit(
            if active {
                "supplier.activated"
            } else {
                "supplier.deactivated"
            },
            "supplier",
            Some(id),
            None,
            None,
            Some(json!({"active": before.is_active})),
            Some(json!({"active": active})),
        )?;
        load(session, id)
    })
}

/// Adds a contact, or replaces one when `contact` names it with its version.
pub fn save_supplier_contact(
    db: &mut Database,
    actor: &Actor,
    supplier_id: &str,
    contact: Option<(&str, i64)>,
    input: &ContactInput,
) -> Result<Supplier> {
    context::write(db, actor, "Edit supplier contact", |session| {
        session.require("supplier.manage", Scope::Business)?;
        let supplier = load(session, supplier_id)?;
        let before = match contact {
            Some((id, version)) => {
                let found = supplier
                    .contacts
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or(OpsError::NotFound("contact"))?;
                check_version(version, found.version)?;
                Some(found)
            }
            None => None,
        };
        let field = |value: &Option<String>, field, label, max| {
            optional_text(value.as_deref().unwrap_or_default(), field, label, max)
        };
        let id = contact.map_or_else(new_id, |(id, _)| Ok(id.to_owned()))?;
        session.connection().execute(
            "INSERT INTO supplier_contact(id,business_id,supplier_id,name,position,phone,email,is_active,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)
             ON CONFLICT(business_id,id) DO UPDATE SET name=?4,position=?5,phone=?6,email=?7,is_active=?8,
                 version=version+1,updated_at=?9",
            params![
                id,
                session.business_id,
                supplier_id,
                text(&input.name, "name", "Contact name", 160)?,
                field(&input.position, "position", "Position", 100)?,
                field(&input.phone, "phone", "Phone", 40)?,
                field(&input.email, "email", "Email", 254)?,
                input.is_active.unwrap_or(true),
                session.now
            ],
        )?;
        let after = load(session, supplier_id)?;
        let summary = |c: &Contact| json!({"name": c.name, "position": c.position, "phone": c.phone, "email": c.email, "active": c.is_active});
        session.audit(
            "supplier.contact_saved",
            "supplier",
            Some(supplier_id),
            None,
            None,
            before.map(summary),
            after.contacts.iter().find(|c| c.id == id).map(summary),
        )?;
        Ok(after)
    })
}

// Statement ----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierStatementEntry {
    /// `opening`, `invoice`, `invoice_reversal`, `payment`, `payment_reversal`, `credit` or `refund`.
    pub kind: String,
    pub source_id: String,
    pub number: String,
    pub supplier_reference: String,
    pub business_date: String,
    pub branch_name: String,
    /// Signed: positive raises what the business owes.
    pub change: String,
    pub balance: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierStatement {
    pub supplier: Supplier,
    pub currency: String,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub opening_balance: String,
    pub closing_balance: String,
    pub entries: Vec<SupplierStatementEntry>,
}

/// Every event that changed what the business owes, in the order it happened.
pub fn supplier_statement(
    db: &Database,
    actor: &Actor,
    id: &str,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<SupplierStatement> {
    context::read(db, actor, |session| {
        session.require("supplier.view", Scope::Any)?;
        let (from, to) = session.optional_period(date_from, date_to)?;
        let supplier = load(session, id)?;
        let (all, branches) = session.branches_with(&["supplier.view"]);
        let mut statement = session.connection().prepare(
            "SELECT e.kind,e.id,e.number,e.reference,e.business_date,b.name,e.change FROM (
               SELECT CASE WHEN is_opening THEN 'opening' ELSE 'invoice' END AS kind,CASE WHEN is_opening THEN 0 ELSE 1 END AS step,
                      id,doc_number AS number,supplier_reference AS reference,business_date,
                      CASE WHEN is_opening THEN business_date ELSE created_at END AS at,branch_id,total_minor AS change
                 FROM supplier_invoice WHERE business_id=?1 AND supplier_id=?2
               UNION ALL
               SELECT 'invoice_reversal',2,i.id,i.doc_number,i.supplier_reference,v.business_date,v.created_at,i.branch_id,-i.total_minor
                 FROM supplier_invoice_reversal v JOIN supplier_invoice i ON i.business_id=v.business_id AND i.id=v.invoice_id
                 WHERE v.business_id=?1 AND i.supplier_id=?2
               UNION ALL
               SELECT 'credit',3,id,doc_number,supplier_reference,business_date,created_at,branch_id,-amount_minor
                 FROM supplier_credit WHERE business_id=?1 AND supplier_id=?2
               UNION ALL
               SELECT CASE direction WHEN 'out' THEN 'payment' ELSE 'refund' END,4,id,doc_number,reference,business_date,created_at,
                      branch_id,CASE direction WHEN 'out' THEN -amount_minor ELSE amount_minor END
                 FROM supplier_payment WHERE business_id=?1 AND supplier_id=?2
               UNION ALL
               SELECT 'payment_reversal',5,p.id,p.doc_number,p.reference,v.business_date,v.created_at,p.branch_id,p.amount_minor
                 FROM supplier_payment_reversal v JOIN supplier_payment p ON p.business_id=v.business_id AND p.id=v.payment_id
                 WHERE v.business_id=?1 AND p.supplier_id=?2
             ) e JOIN branch b ON b.business_id=?1 AND b.id=e.branch_id
             WHERE ?3 OR e.branch_id IN (SELECT value FROM json_each(?4))
             ORDER BY e.at,e.step,e.number",
        )?;
        let mut rows = statement.query(params![session.business_id, id, all, branches])?;
        let money = |minor| format_money(minor, &session.currency);
        let (mut balance, mut opening) = (0_i64, 0_i64);
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let date: String = row.get(4)?;
            let change: i64 = row.get(6)?;
            if to.as_ref().is_some_and(|to| date > *to) {
                continue;
            }
            balance += change;
            if from.as_ref().is_some_and(|from| date < *from) {
                opening = balance;
                continue;
            }
            entries.push(SupplierStatementEntry {
                kind: row.get(0)?,
                source_id: row.get(1)?,
                number: row.get(2)?,
                supplier_reference: row.get(3)?,
                business_date: date,
                branch_name: row.get(5)?,
                change: money(change)?,
                balance: money(balance)?,
            });
        }
        Ok(SupplierStatement {
            supplier,
            currency: session.currency.clone(),
            date_from: from,
            date_to: to,
            opening_balance: money(opening)?,
            closing_balance: money(balance)?,
            entries,
        })
    })
}
