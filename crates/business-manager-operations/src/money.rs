//! Where the money is: accounts, the cash ledger, expenses, transfers, shifts
//! and counts.
//!
//! `cash_entry` is the authority and is append-only; every balance is its sum.
//! Customer and supplier payments post here in their own transaction through
//! [`post_payment`], so a payment without its cash movement cannot exist. This
//! is a controlled record of cash, not a double-entry general ledger: sales,
//! money received, expenses and profit are different figures and stay apart.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, format_money, parse_money};
use crate::context::{
    self, Scope, Session, check_version, new_id, optional_text, search_term, text,
};
use crate::payments::Tender;
use crate::purchasing::Page;
use crate::stock::next_number;
use crate::{OpsError, Result};

// Ledger ---------------------------------------------------------------------------

pub(crate) struct AccountRef {
    pub id: String,
    pub name: String,
    pub branch_id: String,
    pub kind: String,
    pub is_active: bool,
}

pub(crate) fn account_ref(session: &Session<'_>, id: &str) -> Result<AccountRef> {
    session
        .connection()
        .query_row(
            "SELECT id,name,branch_id,kind,is_active FROM money_account WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| {
                Ok(AccountRef {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    branch_id: row.get(2)?,
                    kind: row.get(3)?,
                    is_active: row.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("money account"))
}

impl AccountRef {
    fn require_active(&self) -> Result<()> {
        if self.is_active {
            Ok(())
        } else {
            Err(OpsError::conflict(format!("{} is inactive.", self.name)))
        }
    }
}

fn balance(session: &Session<'_>, account_id: &str) -> Result<i64> {
    Ok(session.connection().query_row(
        "SELECT balance_minor FROM money_account_balance WHERE business_id=?1 AND account_id=?2",
        params![session.business_id, account_id],
        |row| row.get(0),
    )?)
}

fn open_shift_id(session: &Session<'_>, account_id: &str) -> Result<Option<String>> {
    Ok(session
        .connection()
        .query_row(
            "SELECT id FROM cash_shift WHERE business_id=?1 AND account_id=?2 AND status='open'",
            params![session.business_id, account_id],
            |row| row.get(0),
        )
        .optional()?)
}

struct Entry<'a> {
    account: &'a AccountRef,
    entry_type: &'a str,
    amount: i64,
    source_type: &'a str,
    source_id: &'a str,
    reverses_id: Option<&'a str>,
}

/// The only way anything reaches the cash ledger.
fn post(session: &Session<'_>, entry: &Entry<'_>) -> Result<()> {
    let now = balance(session, &entry.account.id)?;
    let next = i128::from(now) + i128::from(entry.amount);
    if next.unsigned_abs() > amounts::MAX_MONEY_MINOR as u128 {
        return Err(OpsError::invalid(
            "amount",
            "The account balance would become too large.",
        ));
    }
    if entry.amount < 0 && next < 0 && entry.account.kind == "cash" {
        return Err(OpsError::conflict(format!(
            "{} holds {} {}. Record its opening balance or move money in first.",
            entry.account.name,
            session.currency,
            format_money(now, &session.currency)?
        )));
    }
    session.connection().execute(
        "INSERT INTO cash_entry(id,business_id,branch_id,account_id,device_id,shift_id,entry_type,amount_minor,
             source_type,source_id,reverses_id,actor_user_id,occurred_at,business_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![new_id()?, session.business_id, entry.account.branch_id, entry.account.id, session.device_id,
            open_shift_id(session, &entry.account.id)?, entry.entry_type, entry.amount, entry.source_type,
            entry.source_id, entry.reverses_id, session.user_id, session.now, session.today],
    )?;
    Ok(())
}

/// The account a payment goes through: the one named, or the branch's usual one
/// for the method.
fn tender_account(session: &Session<'_>, branch_id: &str, tender: &Tender) -> Result<AccountRef> {
    let kind = tender.method.as_str();
    let account = match tender.account_id.as_deref().filter(|a| !a.is_empty()) {
        Some(id) => account_ref(session, id)?,
        None => {
            let usual: Option<String> = session
                .connection()
                .query_row(
                    "SELECT id FROM money_account WHERE business_id=?1 AND branch_id=?2 AND kind=?3 AND is_default=1",
                    params![session.business_id, branch_id, kind],
                    |row| row.get(0),
                )
                .optional()?;
            account_ref(
                session,
                &usual.ok_or_else(|| {
                    OpsError::invalid("accountId", "Choose which account the money went through.")
                })?,
            )?
        }
    };
    account.require_active()?;
    if account.branch_id != branch_id || account.kind != kind {
        return Err(OpsError::invalid(
            "accountId",
            "Choose an account of this branch that matches the payment method.",
        ));
    }
    Ok(account)
}

/// Posts a customer or supplier payment. `amount` is signed: positive is money in.
pub(crate) fn post_payment(
    session: &Session<'_>,
    branch_id: &str,
    tender: &Tender,
    entry_type: &str,
    amount: i64,
    source_type: &str,
    source_id: &str,
) -> Result<()> {
    let account = tender_account(session, branch_id, tender)?;
    post(
        session,
        &Entry {
            account: &account,
            entry_type,
            amount,
            source_type,
            source_id,
            reverses_id: None,
        },
    )
}

/// Undoes every entry a source made. The originals stay.
pub(crate) fn reverse_source(
    session: &Session<'_>,
    source_type: &str,
    source_id: &str,
) -> Result<()> {
    let mut entries: Vec<(String, String, i64)> = {
        let mut statement = session.connection().prepare(
            "SELECT id,account_id,amount_minor FROM cash_entry
             WHERE business_id=?1 AND source_type=?2 AND source_id=?3 AND reverses_id IS NULL",
        )?;
        let rows = statement.query_map(
            params![session.business_id, source_type, source_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    entries.sort_by_key(|e| e.2 > 0);
    for (id, account_id, amount) in entries {
        post(
            session,
            &Entry {
                account: &account_ref(session, &account_id)?,
                entry_type: "reversal",
                amount: -amount,
                source_type,
                source_id,
                reverses_id: Some(&id),
            },
        )?;
    }
    Ok(())
}

// Accounts --------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shift {
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub status: String,
    pub opening: String,
    pub opened_by_name: String,
    /// Local time.
    pub opened_at: String,
    pub closed_by_name: Option<String>,
    pub closed_at: Option<String>,
    pub business_date: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    /// `cash`, `bank` or `mobile_money`.
    pub kind: String,
    pub branch_id: String,
    pub branch_name: String,
    pub is_default: bool,
    pub is_active: bool,
    pub version: i64,
    /// `None` unless the user may view cash.
    pub balance: Option<String>,
    pub has_opening: bool,
    pub open_shift: Option<Shift>,
    /// A difference is waiting for a decision.
    pub count_pending: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountInput {
    pub name: String,
    pub branch_id: String,
    pub kind: String,
    /// Use it when a payment by this method names no account.
    #[serde(default)]
    pub is_default: bool,
}

const SHIFT_SELECT: &str = "
  SELECT h.id,h.account_id,a.name,h.status,h.opening_minor,COALESCE(o.display_name,'Unknown'),
         strftime('%Y-%m-%d %H:%M',h.opened_at,'localtime'),c.display_name,
         strftime('%Y-%m-%d %H:%M',h.closed_at,'localtime'),h.business_date
  FROM cash_shift h
  JOIN money_account a ON a.business_id=h.business_id AND a.id=h.account_id
  LEFT JOIN app_user o ON o.business_id=h.business_id AND o.id=h.opened_by
  LEFT JOIN app_user c ON c.business_id=h.business_id AND c.id=h.closed_by
  WHERE h.business_id=?1";

fn shift_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<Shift> {
    Ok(Shift {
        id: row.get(0)?,
        account_id: row.get(1)?,
        account_name: row.get(2)?,
        status: row.get(3)?,
        opening: format_money(row.get(4)?, &session.currency)?,
        opened_by_name: row.get(5)?,
        opened_at: row.get(6)?,
        closed_by_name: row.get(7)?,
        closed_at: row.get(8)?,
        business_date: row.get(9)?,
    })
}

fn load_shift(session: &Session<'_>, id: &str) -> Result<Shift> {
    let mut statement = session
        .connection()
        .prepare(&format!("{SHIFT_SELECT} AND h.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => shift_row(session, row),
        None => Err(OpsError::NotFound("shift")),
    }
}

fn accounts(session: &Session<'_>, only: Option<&str>) -> Result<Vec<Account>> {
    const USES: [&str; 11] = [
        "cash.view",
        "cash.account.manage",
        "cash.transfer",
        "cash.open",
        "cash.close",
        "cash.reconcile",
        "expense.create",
        "payment.receive",
        "refund.issue",
        "supplier_payment.record",
        "sale.post",
    ];
    let (all, branches) = session.branches_with(&USES);
    let mut statement = session.connection().prepare(
        "SELECT a.id,a.name,a.kind,a.branch_id,b.name,a.is_default,a.is_active,a.version,k.balance_minor,
                EXISTS(SELECT 1 FROM cash_document d WHERE d.business_id=a.business_id AND d.account_id=a.id
                       AND d.doc_type='opening' AND d.status='posted'),
                EXISTS(SELECT 1 FROM cash_count c WHERE c.business_id=a.business_id AND c.account_id=a.id AND c.status='pending')
         FROM money_account a
         JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
         JOIN money_account_balance k ON k.business_id=a.business_id AND k.account_id=a.id
         WHERE a.business_id=?1 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3))) AND (?4 IS NULL OR a.id=?4)
           AND (?5 IS NULL OR a.branch_id=?5)
         ORDER BY lower(b.name),a.is_active DESC,a.kind<>'cash',a.is_default DESC,lower(a.name)",
    )?;
    let mut rows = statement.query(params![
        session.business_id,
        all,
        branches,
        only,
        session.money_branch()
    ])?;
    let mut accounts = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let branch_id: String = row.get(3)?;
        accounts.push(Account {
            name: row.get(1)?,
            kind: row.get(2)?,
            branch_name: row.get(4)?,
            is_default: row.get(5)?,
            is_active: row.get(6)?,
            version: row.get(7)?,
            balance: session
                .allows("cash.view", Scope::Branch(&branch_id))
                .then(|| format_money(row.get(8)?, &session.currency))
                .transpose()?,
            has_opening: row.get(9)?,
            count_pending: row.get(10)?,
            open_shift: open_shift_id(session, &id)?
                .map(|shift| load_shift(session, &shift))
                .transpose()?,
            branch_id,
            id,
        });
    }
    Ok(accounts)
}

fn load_account(session: &Session<'_>, id: &str) -> Result<Account> {
    accounts(session, Some(id))?
        .pop()
        .ok_or(OpsError::NotFound("money account"))
}

/// Accounts of the branches where the user handles money.
pub fn list_accounts(db: &Database, actor: &Actor) -> Result<Vec<Account>> {
    context::read(db, actor, |session| accounts(session, None))
}

fn account_json(a: &Account) -> serde_json::Value {
    json!({"name": a.name, "kind": a.kind, "branch": a.branch_name, "usual": a.is_default, "active": a.is_active})
}

/// Adds an account, or renames one and says whether it is the usual one.
/// `existing` is its id and the version it was opened at.
pub fn save_account(
    db: &mut Database,
    actor: &Actor,
    existing: Option<(&str, i64)>,
    input: &AccountInput,
) -> Result<Account> {
    context::write(db, actor, "Manage money account", |session| {
        session.require("cash.account.manage", Scope::Branch(&input.branch_id))?;
        let name = text(&input.name, "name", "Account name", 80)?;
        let before = existing
            .map(|(id, _)| load_account(session, id))
            .transpose()?;
        if let (Some(before), Some((_, version))) = (&before, existing) {
            check_version(version, before.version)?;
            if before.branch_id != input.branch_id || before.kind != input.kind {
                return Err(OpsError::conflict(
                    "An account keeps its branch and kind. Add a new one instead.",
                ));
            }
            if before.is_default && !input.is_default {
                return Err(OpsError::invalid(
                    "isDefault",
                    "Make another account the usual one instead.",
                ));
            }
            if input.is_default && !before.is_active {
                return Err(OpsError::conflict("Activate the account first."));
            }
        } else if !["cash", "bank", "mobile_money"].contains(&input.kind.as_str()) {
            return Err(OpsError::invalid(
                "kind",
                "Choose cash, bank or mobile money.",
            ));
        }
        let branch_ok: bool = session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM branch WHERE business_id=?1 AND id=?2 AND is_active=1)",
            params![session.business_id, input.branch_id],
            |row| row.get(0),
        )?;
        if !branch_ok {
            return Err(OpsError::NotFound("branch"));
        }
        let taken: bool = session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM money_account WHERE business_id=?1 AND branch_id=?2 AND lower(name)=lower(?3) AND id IS NOT ?4)",
            params![session.business_id, input.branch_id, name, existing.map(|e| e.0)],
            |row| row.get(0),
        )?;
        if taken {
            return Err(OpsError::conflict(
                "This branch already has an account with that name.",
            ));
        }
        let id = existing.map_or_else(new_id, |(id, _)| Ok(id.to_owned()))?;
        if input.is_default {
            session.connection().execute(
                "UPDATE money_account SET is_default=0,version=version+1,updated_at=?5
                 WHERE business_id=?1 AND branch_id=?2 AND kind=?3 AND is_default=1 AND id<>?4",
                params![
                    session.business_id,
                    input.branch_id,
                    input.kind,
                    id,
                    session.now
                ],
            )?;
        }
        session.connection().execute(
            "INSERT INTO money_account(id,business_id,branch_id,name,kind,is_default,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?7)
             ON CONFLICT(business_id,id) DO UPDATE SET name=?4,is_default=?6,version=version+1,updated_at=?7",
            params![id, session.business_id, input.branch_id, name, input.kind, input.is_default, session.now],
        )?;
        let after = load_account(session, &id)?;
        session.audit(
            if before.is_some() {
                "cash.account_updated"
            } else {
                "cash.account_created"
            },
            "money_account",
            Some(&id),
            Some(&input.branch_id),
            None,
            before.as_ref().map(account_json),
            Some(account_json(&after)),
        )?;
        Ok(after)
    })
}

/// An account is retired only when it is empty, idle and not the usual one.
pub fn set_account_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<Account> {
    context::write(db, actor, "Change money account status", |session| {
        let account = account_ref(session, id)?;
        session.require("cash.account.manage", Scope::Branch(&account.branch_id))?;
        let before = load_account(session, id)?;
        check_version(version, before.version)?;
        if before.is_active == active {
            return Ok(before);
        }
        if !active {
            if before.is_default {
                return Err(OpsError::conflict(
                    "Make another account the usual one first.",
                ));
            }
            if before.open_shift.is_some() || before.count_pending || balance(session, id)? != 0 {
                return Err(OpsError::conflict(
                    "Close its shift, settle its count and move its money out first.",
                ));
            }
        }
        session.connection().execute(
            "UPDATE money_account SET is_active=?3,version=version+1,updated_at=?4 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, active, session.now],
        )?;
        let after = load_account(session, id)?;
        session.audit(
            if active {
                "cash.account_activated"
            } else {
                "cash.account_deactivated"
            },
            "money_account",
            Some(id),
            Some(&account.branch_id),
            None,
            Some(account_json(&before)),
            Some(account_json(&after)),
        )?;
        Ok(after)
    })
}

// Expense categories ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseCategory {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    pub version: i64,
}

fn categories(session: &Session<'_>) -> Result<Vec<ExpenseCategory>> {
    let mut statement = session.connection().prepare(
        "SELECT id,name,is_active,version FROM expense_category WHERE business_id=?1 ORDER BY is_active DESC,lower(name)",
    )?;
    let rows = statement.query_map([&session.business_id], |row| {
        Ok(ExpenseCategory {
            id: row.get(0)?,
            name: row.get(1)?,
            is_active: row.get(2)?,
            version: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn list_expense_categories(db: &Database, actor: &Actor) -> Result<Vec<ExpenseCategory>> {
    context::read(db, actor, |session| {
        if !session.allows("expense.create", Scope::Any) {
            session.require("expense.view", Scope::Any)?;
        }
        categories(session)
    })
}

/// What most shops pay for. The owner may stop using any of them, and add others.
const STARTING_CATEGORIES: [&str; 12] = [
    "Rent",
    "Wages",
    "Transport",
    "Electricity",
    "Water",
    "Airtime and internet",
    "Repairs",
    "Packaging",
    "Cleaning",
    "Security",
    "Bank and mobile money charges",
    "Other",
];

/// Gives a business without any expense categories the usual ones, because
/// nobody can record an expense before there is one to choose.
///
/// Only the owner, on the first computer. The other branches receive the same
/// records from there; made twice, they would clash.
pub fn start_expense_categories(db: &mut Database, actor: &Actor) -> Result<bool> {
    let needed = context::read(db, actor, |session| {
        Ok(session.is_owner
            && session.connection().query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM expense_category WHERE business_id=?1)
                    AND NOT EXISTS(SELECT 1 FROM audit_log WHERE business_id=?1 AND action='sync.joined')",
                [&session.business_id],
                |row| row.get(0),
            )?)
    })?;
    if !needed {
        return Ok(false);
    }
    context::write(db, actor, "Start expense categories", |session| {
        for name in STARTING_CATEGORIES {
            session.connection().execute(
                "INSERT INTO expense_category(id,business_id,name,is_active,created_at,updated_at) VALUES (?1,?2,?3,1,?4,?4)",
                params![new_id()?, session.business_id, name, session.now],
            )?;
        }
        session.audit_event(
            "expense.categories_started",
            "business",
            Some(&session.business_id),
            Some(json!({"names": STARTING_CATEGORIES})),
        )
    })?;
    Ok(true)
}

pub fn save_expense_category(
    db: &mut Database,
    actor: &Actor,
    existing: Option<(&str, i64)>,
    name: &str,
    active: bool,
) -> Result<Vec<ExpenseCategory>> {
    context::write(db, actor, "Manage expense category", |session| {
        session.require("expense.approve", Scope::Business)?;
        let name = text(name, "name", "Category name", 80)?;
        let known = categories(session)?;
        let before = match existing {
            Some((id, version)) => {
                let found = known
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or(OpsError::NotFound("expense category"))?;
                check_version(version, found.version)?;
                Some(json!({"name": found.name, "active": found.is_active}))
            }
            None => None,
        };
        if known.iter().any(|c| {
            c.name.to_lowercase() == name.to_lowercase()
                && existing.is_none_or(|(id, _)| id != c.id)
        }) {
            return Err(OpsError::conflict("That category already exists."));
        }
        let id = existing.map_or_else(new_id, |(id, _)| Ok(id.to_owned()))?;
        session.connection().execute(
            "INSERT INTO expense_category(id,business_id,name,is_active,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5)
             ON CONFLICT(business_id,id) DO UPDATE SET name=?3,is_active=?4,version=version+1,updated_at=?5",
            params![id, session.business_id, name, active, session.now],
        )?;
        session.audit(
            "expense.category_saved",
            "expense_category",
            Some(&id),
            None,
            None,
            before,
            Some(json!({"name": name, "active": active})),
        )?;
        categories(session)
    })
}

// Money records -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordType {
    /// What an account held when it was first used here.
    Opening,
    Expense,
    /// Between two accounts of the same branch.
    Transfer,
    /// The owner put money in.
    Contribution,
    /// The owner took money out.
    Drawing,
}

impl RecordType {
    fn parts(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Opening => ("opening", "OPB", "cash.opening"),
            Self::Expense => ("expense", "EXP", "expense.create"),
            Self::Transfer => ("transfer", "MTR", "cash.transfer"),
            Self::Contribution => ("contribution", "OWI", "cash.owner"),
            Self::Drawing => ("drawing", "OWO", "cash.owner"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordInput {
    pub doc_type: RecordType,
    pub account_id: String,
    pub to_account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount: String,
    pub payee: Option<String>,
    pub reference: Option<String>,
    pub note: Option<String>,
    /// The owner may record and approve their own expense in one step.
    #[serde(default)]
    pub post_now: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoneyRecord {
    pub id: String,
    pub number: String,
    pub doc_type: String,
    /// `pending`, `posted`, `rejected` or `reversed`.
    pub status: String,
    pub branch_id: String,
    pub branch_name: String,
    pub account_id: String,
    pub account_name: String,
    pub to_account_name: Option<String>,
    pub category_name: Option<String>,
    pub payee: String,
    pub reference: String,
    pub note: String,
    pub currency: String,
    pub amount: String,
    pub business_date: String,
    pub posted_date: Option<String>,
    pub created_by_name: String,
    pub decided_by_name: Option<String>,
    pub decision_note: Option<String>,
    pub reversed_by_name: Option<String>,
    pub reversal_reason: Option<String>,
    pub can_approve: bool,
    pub can_reject: bool,
    pub can_reverse: bool,
}

const RECORD_SELECT: &str = "
  SELECT d.id,d.doc_number,d.doc_type,d.status,d.branch_id,b.name,d.account_id,a.name,t.name,g.name,d.payee,d.reference,
         d.note,d.amount_minor,d.business_date,d.posted_date,COALESCE(c.display_name,'Unknown'),x.display_name,d.decision_note,
         v.display_name,d.reversal_reason,d.created_by
  FROM cash_document d
  JOIN branch b ON b.business_id=d.business_id AND b.id=d.branch_id
  JOIN money_account a ON a.business_id=d.business_id AND a.id=d.account_id
  LEFT JOIN money_account t ON t.business_id=d.business_id AND t.id=d.to_account_id
  LEFT JOIN expense_category g ON g.business_id=d.business_id AND g.id=d.category_id
  LEFT JOIN app_user c ON c.business_id=d.business_id AND c.id=d.created_by
  LEFT JOIN app_user x ON x.business_id=d.business_id AND x.id=d.decided_by
  LEFT JOIN app_user v ON v.business_id=d.business_id AND v.id=d.reversed_by
  WHERE d.business_id=?1";

fn record_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<(MoneyRecord, String)> {
    let branch_id: String = row.get(4)?;
    let status: String = row.get(3)?;
    let created_by: String = row.get(21)?;
    let own = created_by == session.user_id;
    let allows = |code| session.allows(code, Scope::Branch(&branch_id));
    let (pending, approver) = (status == "pending", allows("expense.approve"));
    Ok((
        MoneyRecord {
            id: row.get(0)?,
            number: row.get(1)?,
            doc_type: row.get(2)?,
            branch_name: row.get(5)?,
            account_id: row.get(6)?,
            account_name: row.get(7)?,
            to_account_name: row.get(8)?,
            category_name: row.get(9)?,
            payee: row.get(10)?,
            reference: row.get(11)?,
            note: row.get(12)?,
            currency: session.currency.clone(),
            amount: format_money(row.get(13)?, &session.currency)?,
            business_date: row.get(14)?,
            posted_date: row.get(15)?,
            created_by_name: row.get(16)?,
            decided_by_name: row.get(17)?,
            decision_note: row.get(18)?,
            reversed_by_name: row.get(19)?,
            reversal_reason: row.get(20)?,
            can_approve: pending && approver && (session.in_charge || !own),
            can_reject: pending && (approver || own),
            can_reverse: status == "posted" && allows("cash.reverse"),
            status,
            branch_id,
        },
        created_by,
    ))
}

fn load_record(session: &Session<'_>, id: &str) -> Result<(MoneyRecord, String)> {
    let mut statement = session
        .connection()
        .prepare(&format!("{RECORD_SELECT} AND d.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => record_row(session, row),
        None => Err(OpsError::NotFound("money record")),
    }
}

fn record_json(r: &MoneyRecord) -> serde_json::Value {
    json!({
        "number": r.number, "type": r.doc_type, "status": r.status, "account": r.account_name,
        "toAccount": r.to_account_name, "category": r.category_name, "payee": r.payee, "reference": r.reference,
        "amount": format!("{} {}", r.currency, r.amount),
    })
}

/// The audit group a record belongs to: expenses apart from other cash records.
fn action(doc_type: &str, event: &str) -> String {
    match doc_type {
        "expense" => format!("expense.{event}"),
        other => format!("cash.{other}_{event}"),
    }
}

fn post_record(session: &Session<'_>, id: &str) -> Result<()> {
    let (doc_type, account, to_account, amount): (String, String, Option<String>, i64) =
        session.connection().query_row(
            "SELECT doc_type,account_id,to_account_id,amount_minor FROM cash_document WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    let account = account_ref(session, &account)?;
    account.require_active()?;
    let entry = |account, entry_type, amount| {
        post(
            session,
            &Entry {
                account,
                entry_type,
                amount,
                source_type: "cash_document",
                source_id: id,
                reverses_id: None,
            },
        )
    };
    match (doc_type.as_str(), to_account) {
        ("transfer", Some(to)) => {
            let to = account_ref(session, &to)?;
            to.require_active()?;
            entry(&account, "transfer_out", -amount)?;
            entry(&to, "transfer_in", amount)
        }
        (kind @ ("opening" | "contribution"), _) => entry(&account, kind, amount),
        (kind, _) => entry(&account, kind, -amount),
    }
}

/// Records an expense, transfer, opening balance or the owner's own money. An
/// expense waits for approval; the others move money at once.
pub fn create_record(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &RecordInput,
) -> Result<MoneyRecord> {
    context::write(db, actor, "Record money", |session| {
        let account = account_ref(session, &input.account_id)?;
        let (kind, code, permission) = input.doc_type.parts();
        session.require(permission, Scope::Branch(&account.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return Ok(load_record(session, &id)?.0);
        }
        account.require_active()?;
        let is_expense = input.doc_type == RecordType::Expense;
        if is_expense && input.post_now && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "expense.approve".to_owned(),
                message: "Someone else must approve your expense.".to_owned(),
            });
        }
        let given = |value: &Option<String>| value.clone().filter(|v| !v.trim().is_empty());
        let to_account = match (input.doc_type, given(&input.to_account_id)) {
            (RecordType::Transfer, Some(id)) => {
                let to = account_ref(session, &id)?;
                to.require_active()?;
                if to.id == account.id {
                    return Err(OpsError::invalid(
                        "toAccountId",
                        "Choose two different accounts.",
                    ));
                }
                // Each branch's money is written by its own computer (ADR-04).
                if to.branch_id != account.branch_id {
                    return Err(OpsError::invalid(
                        "toAccountId",
                        "Money can be moved only between accounts of the same branch.",
                    ));
                }
                Some(to.id)
            }
            (RecordType::Transfer, None) => {
                return Err(OpsError::invalid(
                    "toAccountId",
                    "Choose where the money went.",
                ));
            }
            _ => None,
        };
        let category = match (is_expense, given(&input.category_id)) {
            (true, Some(id)) => {
                let known = categories(session)?;
                let found = known
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or(OpsError::NotFound("expense category"))?;
                if !found.is_active {
                    return Err(OpsError::conflict(format!("{} is inactive.", found.name)));
                }
                Some(id)
            }
            (true, None) => {
                return Err(OpsError::invalid(
                    "categoryId",
                    "Choose what the expense was for.",
                ));
            }
            (false, _) => None,
        };
        let has_opening: bool = session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM cash_document WHERE business_id=?1 AND account_id=?2 AND doc_type='opening' AND status='posted')",
            params![session.business_id, account.id],
            |row| row.get(0),
        )?;
        if input.doc_type == RecordType::Opening && has_opening {
            return Err(OpsError::conflict(format!(
                "{} already has an opening balance. Reconcile it instead.",
                account.name
            )));
        }
        let amount = parse_money(&input.amount, &session.currency, "amount")?;
        if amount == 0 {
            return Err(OpsError::invalid(
                "amount",
                "The amount must be above zero.",
            ));
        }
        let field = |value: &Option<String>, field, label, max| {
            optional_text(value.as_deref().unwrap_or_default(), field, label, max)
        };
        let payee = field(&input.payee, "payee", "Paid to", 160)?;
        let reference = field(&input.reference, "reference", "Reference", 80)?;
        let note = field(&input.note, "note", "Note", 240)?;
        let posted = !is_expense || input.post_now;
        let id = new_id()?;
        let decided = (is_expense && posted).then_some((&session.user_id, &session.now));
        session.connection().execute(
            "INSERT INTO cash_document(id,business_id,branch_id,device_id,doc_type,doc_number,status,account_id,to_account_id,
                 category_id,payee,reference,note,amount_minor,created_by,created_at,business_date,decided_by,decided_at,posted_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![id, session.business_id, account.branch_id, session.device_id, kind,
                next_number(session, "cash_document", &format!("doc_type='{kind}'"), code)?,
                if posted { "posted" } else { "pending" }, account.id, to_account, category, payee, reference, note, amount,
                session.user_id, session.now, session.today, decided.map(|d| d.0), decided.map(|d| d.1),
                posted.then_some(&session.today)],
        )?;
        if posted {
            post_record(session, &id)?;
        }
        let record = load_record(session, &id)?.0;
        session.audit(
            &action(kind, if posted { "posted" } else { "requested" }),
            "cash_document",
            Some(&id),
            Some(&account.branch_id),
            Some(&note),
            None,
            Some(record_json(&record)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(record)
    })
}

/// Accepts or refuses an expense. Money moves only when it is accepted.
pub fn decide_expense(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    approve: bool,
    note: Option<&str>,
) -> Result<MoneyRecord> {
    let operation = if approve {
        "Approve expense"
    } else {
        "Reject expense"
    };
    context::write(db, actor, operation, |session| {
        let (before, created_by) = load_record(session, id)?;
        let own = created_by == session.user_id;
        // Whoever asked may withdraw the request.
        if approve || !own {
            session.require("expense.approve", Scope::Branch(&before.branch_id))?;
        }
        if before.status != "pending" {
            return Err(OpsError::conflict("This expense has already been decided."));
        }
        if approve && own && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "expense.approve".to_owned(),
                message: "You cannot approve your own expense.".to_owned(),
            });
        }
        let note = note.unwrap_or_default();
        let note = if approve {
            optional_text(note, "note", "Note", 240)?
        } else {
            text(note, "note", "Reason", 240)?
        };
        session.connection().execute(
            "UPDATE cash_document SET status=?3,decided_by=?4,decided_at=?5,decision_note=?6,posted_date=?7
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, if approve { "posted" } else { "rejected" }, session.user_id, session.now,
                note, approve.then_some(&session.today)],
        )?;
        if approve {
            post_record(session, id)?;
        }
        let after = load_record(session, id)?.0;
        session.audit(
            if approve {
                "expense.posted"
            } else {
                "expense.rejected"
            },
            "cash_document",
            Some(id),
            Some(&before.branch_id),
            Some(&note),
            Some(json!({"status": "pending"})),
            Some(record_json(&after)),
        )?;
        Ok(after)
    })
}

/// Corrects a posted record with opposite entries. The original stays.
pub fn reverse_record(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    reason: &str,
) -> Result<MoneyRecord> {
    context::write(db, actor, "Reverse money record", |session| {
        let before = load_record(session, id)?.0;
        session.require("cash.reverse", Scope::Branch(&before.branch_id))?;
        if before.status != "posted" {
            return Err(OpsError::conflict(
                "Only a posted record can be reversed, and only once.",
            ));
        }
        let reason = text(reason, "reason", "Reason", 240)?;
        session.connection().execute(
            "UPDATE cash_document SET status='reversed',reversed_by=?3,reversed_at=?4,reversal_reason=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.user_id, session.now, reason],
        )?;
        reverse_source(session, "cash_document", id)?;
        let after = load_record(session, id)?.0;
        session.audit(
            &action(&before.doc_type, "reversed"),
            "cash_document",
            Some(id),
            Some(&before.branch_id),
            Some(&reason),
            Some(json!({"status": "posted"})),
            Some(record_json(&after)),
        )?;
        Ok(after)
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoneyFilter {
    /// Number, payee or reference.
    pub search: Option<String>,
    pub branch_id: Option<String>,
    pub account_id: Option<String>,
    /// A record type, or an entry type when listing movements.
    pub kind: Option<String>,
    pub status: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

fn blank(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

/// Money records, newest first. Without `cash.view` only expenses are listed.
pub fn list_records(
    db: &Database,
    actor: &Actor,
    filter: &MoneyFilter,
) -> Result<Page<MoneyRecord>> {
    let limit = filter.limit.unwrap_or(50).clamp(1, 200);
    context::read(db, actor, |session| {
        let (cash_all, cash) = session.branches_with(&["cash.view"]);
        let (expense_all, expense) =
            session.branches_with(&["cash.view", "expense.view", "expense.approve"]);
        if !expense_all && expense == "[]" {
            return Err(OpsError::denied("expense.view"));
        }
        let (from, to) =
            session.optional_period(filter.date_from.as_deref(), filter.date_to.as_deref())?;
        let mut statement = session.connection().prepare(&format!(
            "{RECORD_SELECT}
               AND ((?2 OR d.branch_id IN (SELECT value FROM json_each(?3)))
                 OR (d.doc_type='expense' AND (?4 OR d.branch_id IN (SELECT value FROM json_each(?5)))))
               AND (?6 IS NULL OR instr(lower(d.doc_number),?6)>0 OR instr(lower(d.payee),?6)>0 OR instr(lower(d.reference),?6)>0)
               AND (?7 IS NULL OR d.branch_id=?7) AND (?8 IS NULL OR d.account_id=?8 OR d.to_account_id=?8)
               AND (?9 IS NULL OR d.doc_type=?9) AND (?10 IS NULL OR d.status=?10)
               AND (?11 IS NULL OR d.business_date>=?11) AND (?12 IS NULL OR d.business_date<=?12)
             ORDER BY d.rowid DESC LIMIT ?13 OFFSET ?14"
        ))?;
        let mut rows = statement.query(params![
            session.business_id,
            cash_all,
            cash,
            expense_all,
            expense,
            search_term(filter.search.as_deref()),
            blank(&filter.branch_id),
            blank(&filter.account_id),
            blank(&filter.kind),
            blank(&filter.status),
            from,
            to,
            i64::from(limit) + 1,
            i64::from(filter.offset.unwrap_or(0))
        ])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            items.push(record_row(session, row)?.0);
        }
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(Page { items, has_more })
    })
}

// Shifts and counts ----------------------------------------------------------------

/// Starts a shift. The cash found must equal the ledger; a difference is
/// settled by a count first, so it is not blamed on the wrong person.
pub fn open_shift(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    account_id: &str,
    counted: &str,
) -> Result<Shift> {
    context::write(db, actor, "Open cash shift", |session| {
        let account = account_ref(session, account_id)?;
        session.require("cash.open", Scope::Branch(&account.branch_id))?;
        let payload = json!({"accountId": account_id, "counted": counted});
        if let Some(id) = session.replay(request_id, &payload)? {
            return load_shift(session, &id);
        }
        account.require_active()?;
        if account.kind != "cash" {
            return Err(OpsError::invalid(
                "accountId",
                "A shift is opened on a cash account.",
            ));
        }
        if open_shift_id(session, account_id)?.is_some() {
            return Err(OpsError::conflict(format!(
                "{} already has an open shift.",
                account.name
            )));
        }
        let counted = parse_money(counted, &session.currency, "counted")?;
        if counted != balance(session, account_id)? {
            return Err(OpsError::conflict(
                "The cash found does not match the records. Reconcile the account before opening a shift.",
            ));
        }
        let id = new_id()?;
        session.connection().execute(
            "INSERT INTO cash_shift(id,business_id,branch_id,account_id,device_id,opening_minor,opened_by,opened_at,business_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![id, session.business_id, account.branch_id, account_id, session.device_id, counted, session.user_id,
                session.now, session.today],
        )?;
        let shift = load_shift(session, &id)?;
        session.audit(
            "cash.shift_opened",
            "cash_shift",
            Some(&id),
            Some(&account.branch_id),
            None,
            None,
            Some(json!({"account": account.name, "opening": shift.opening})),
        )?;
        session.remember(request_id, &payload, &id)?;
        Ok(shift)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CountInput {
    pub account_id: String,
    /// The cash counted, or the balance on the bank or mobile money statement.
    pub counted: String,
    /// Needed when it differs from the records.
    pub reason: Option<String>,
    /// Also closes the account's open shift.
    #[serde(default)]
    pub close_shift: bool,
    /// The owner may accept the difference in the same step.
    #[serde(default)]
    pub accept_now: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub id: String,
    pub number: String,
    pub account_id: String,
    pub account_name: String,
    pub branch_id: String,
    pub shift_id: Option<String>,
    /// `pending`, `posted` or `rejected`.
    pub status: String,
    pub expected: String,
    pub counted: String,
    /// Signed: negative is money missing.
    pub difference: String,
    pub reason: String,
    pub business_date: String,
    pub created_by_name: String,
    pub decided_by_name: Option<String>,
    pub decision_note: Option<String>,
    pub can_decide: bool,
}

const COUNT_SELECT: &str = "
  SELECT n.id,n.doc_number,n.account_id,a.name,n.branch_id,n.shift_id,n.status,n.expected_minor,n.counted_minor,n.reason,
         n.business_date,COALESCE(c.display_name,'Unknown'),x.display_name,n.decision_note,n.created_by
  FROM cash_count n
  JOIN money_account a ON a.business_id=n.business_id AND a.id=n.account_id
  LEFT JOIN app_user c ON c.business_id=n.business_id AND c.id=n.created_by
  LEFT JOIN app_user x ON x.business_id=n.business_id AND x.id=n.decided_by
  WHERE n.business_id=?1";

fn count_row(session: &Session<'_>, row: &rusqlite::Row<'_>) -> Result<(Count, String, i64)> {
    let (expected, counted): (i64, i64) = (row.get(7)?, row.get(8)?);
    let branch_id: String = row.get(4)?;
    let status: String = row.get(6)?;
    let created_by: String = row.get(14)?;
    let money = |minor| format_money(minor, &session.currency);
    Ok((
        Count {
            id: row.get(0)?,
            number: row.get(1)?,
            account_id: row.get(2)?,
            account_name: row.get(3)?,
            shift_id: row.get(5)?,
            expected: money(expected)?,
            counted: money(counted)?,
            difference: money(counted - expected)?,
            reason: row.get(9)?,
            business_date: row.get(10)?,
            created_by_name: row.get(11)?,
            decided_by_name: row.get(12)?,
            decision_note: row.get(13)?,
            can_decide: status == "pending"
                && session.allows("cash.adjust.approve", Scope::Branch(&branch_id))
                && (session.in_charge || created_by != session.user_id),
            status,
            branch_id,
        },
        created_by,
        counted - expected,
    ))
}

fn load_count(session: &Session<'_>, id: &str) -> Result<(Count, String, i64)> {
    let mut statement = session
        .connection()
        .prepare(&format!("{COUNT_SELECT} AND n.id=?2"))?;
    let mut rows = statement.query(params![session.business_id, id])?;
    match rows.next()? {
        Some(row) => count_row(session, row),
        None => Err(OpsError::NotFound("count")),
    }
}

fn count_json(count: &Count) -> serde_json::Value {
    json!({
        "number": count.number, "account": count.account_name, "expected": count.expected, "counted": count.counted,
        "difference": count.difference, "status": count.status, "closedShift": count.shift_id.is_some(),
    })
}

fn post_difference(session: &Session<'_>, count: &Count, difference: i64) -> Result<()> {
    if difference == 0 {
        return Ok(());
    }
    post(
        session,
        &Entry {
            account: &account_ref(session, &count.account_id)?,
            entry_type: "adjustment",
            amount: difference,
            source_type: "cash_count",
            source_id: &count.id,
            reverses_id: None,
        },
    )
}

/// Compares an account with what is really there, optionally closing its shift.
/// A difference waits for someone else to accept it.
pub fn submit_count(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &CountInput,
) -> Result<Count> {
    context::write(db, actor, "Count money", |session| {
        let account = account_ref(session, &input.account_id)?;
        let permission = if input.close_shift {
            "cash.close"
        } else {
            "cash.reconcile"
        };
        session.require(permission, Scope::Branch(&account.branch_id))?;
        if let Some(id) = session.replay(request_id, input)? {
            return Ok(load_count(session, &id)?.0);
        }
        account.require_active()?;
        let shift = open_shift_id(session, &account.id)?;
        if input.close_shift && shift.is_none() {
            return Err(OpsError::conflict(format!(
                "{} has no open shift.",
                account.name
            )));
        }
        let waiting: bool = session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM cash_count WHERE business_id=?1 AND account_id=?2 AND status='pending')",
            params![session.business_id, account.id],
            |row| row.get(0),
        )?;
        if waiting {
            return Err(OpsError::conflict(format!(
                "An earlier difference on {} is waiting for a decision.",
                account.name
            )));
        }
        let counted = parse_money(&input.counted, &session.currency, "counted")?;
        let expected = balance(session, &account.id)?;
        let difference = counted - expected;
        let reason = optional_text(
            input.reason.as_deref().unwrap_or_default(),
            "reason",
            "Reason",
            240,
        )?;
        if difference != 0 && reason.is_empty() {
            return Err(OpsError::invalid(
                "reason",
                format!(
                    "The records show {} {}. Explain the difference.",
                    session.currency,
                    format_money(expected, &session.currency)?
                ),
            ));
        }
        if difference != 0 && input.accept_now && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "cash.adjust.approve".to_owned(),
                message: "Someone else must accept the difference.".to_owned(),
            });
        }
        let posted = difference == 0 || input.accept_now;
        let decided = (difference != 0 && posted).then_some((&session.user_id, &session.now));
        let id = new_id()?;
        let closing = shift.filter(|_| input.close_shift);
        session.connection().execute(
            "INSERT INTO cash_count(id,business_id,branch_id,device_id,account_id,shift_id,doc_number,status,expected_minor,
                 counted_minor,reason,created_by,created_at,business_date,decided_by,decided_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![id, session.business_id, account.branch_id, session.device_id, account.id, closing,
                next_number(session, "cash_count", "1=1", "MCT")?, if posted { "posted" } else { "pending" }, expected, counted,
                reason, session.user_id, session.now, session.today, decided.map(|d| d.0), decided.map(|d| d.1)],
        )?;
        let (count, _, difference) = load_count(session, &id)?;
        if posted {
            post_difference(session, &count, difference)?;
        }
        if let Some(shift) = &closing {
            session.connection().execute(
                "UPDATE cash_shift SET status='closed',closed_by=?3,closed_at=?4 WHERE business_id=?1 AND id=?2",
                params![session.business_id, shift, session.user_id, session.now],
            )?;
        }
        session.audit(
            if closing.is_some() {
                "cash.shift_closed"
            } else {
                "cash.reconciled"
            },
            "cash_count",
            Some(&id),
            Some(&account.branch_id),
            Some(&reason),
            None,
            Some(count_json(&count)),
        )?;
        session.remember(request_id, input, &id)?;
        Ok(count)
    })
}

/// Accepts a difference, which adjusts the account, or rejects it, which leaves
/// the records as they were so the account can be counted again.
pub fn decide_count(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    accept: bool,
    note: Option<&str>,
) -> Result<Count> {
    context::write(db, actor, "Decide cash difference", |session| {
        let (before, created_by, difference) = load_count(session, id)?;
        session.require("cash.adjust.approve", Scope::Branch(&before.branch_id))?;
        if before.status != "pending" {
            return Err(OpsError::conflict(
                "This difference has already been decided.",
            ));
        }
        if created_by == session.user_id && !session.in_charge {
            return Err(OpsError::Denied {
                permission: "cash.adjust.approve".to_owned(),
                message: "You cannot accept your own difference.".to_owned(),
            });
        }
        let note = note.unwrap_or_default();
        let note = if accept {
            optional_text(note, "note", "Note", 240)?
        } else {
            text(note, "note", "Reason", 240)?
        };
        session.connection().execute(
            "UPDATE cash_count SET status=?3,decided_by=?4,decided_at=?5,decision_note=?6 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, if accept { "posted" } else { "rejected" }, session.user_id, session.now, note],
        )?;
        if accept {
            post_difference(session, &before, difference)?;
        }
        let after = load_count(session, id)?.0;
        session.audit(
            if accept {
                "cash.difference_accepted"
            } else {
                "cash.difference_rejected"
            },
            "cash_count",
            Some(id),
            Some(&before.branch_id),
            Some(&note),
            Some(json!({"status": "pending"})),
            Some(count_json(&after)),
        )?;
        Ok(after)
    })
}

/// Counts, newest first. `status` narrows them, for example to `pending`.
pub fn list_counts(db: &Database, actor: &Actor, filter: &MoneyFilter) -> Result<Vec<Count>> {
    let limit = filter.limit.unwrap_or(50).clamp(1, 200);
    context::read(db, actor, |session| {
        let (all, branches) = session.branches_with(&["cash.view", "cash.adjust.approve"]);
        if !all && branches == "[]" {
            return Err(OpsError::denied("cash.view"));
        }
        let mut statement = session.connection().prepare(&format!(
            "{COUNT_SELECT} AND (?2 OR n.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR n.account_id=?4) AND (?5 IS NULL OR n.status=?5) AND (?6 IS NULL OR n.branch_id=?6)
             ORDER BY n.rowid DESC LIMIT ?7 OFFSET ?8"
        ))?;
        let mut rows = statement.query(params![
            session.business_id,
            all,
            branches,
            blank(&filter.account_id),
            blank(&filter.status),
            blank(&filter.branch_id),
            i64::from(limit),
            i64::from(filter.offset.unwrap_or(0))
        ])?;
        let mut counts = Vec::new();
        while let Some(row) = rows.next()? {
            counts.push(count_row(session, row)?.0);
        }
        Ok(counts)
    })
}

// History and position ---------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashEntry {
    pub id: String,
    pub local_time: String,
    pub business_date: String,
    pub account_name: String,
    pub branch_name: String,
    pub entry_type: String,
    /// Signed: positive is money in.
    pub amount: String,
    pub source_type: String,
    pub source_id: String,
    pub source_number: String,
    /// The customer, supplier, payee or reason behind it.
    pub detail: String,
    pub reference: String,
    pub actor_name: String,
    pub is_reversed: bool,
}

/// Every movement of money with its source, person, account and reference.
pub fn list_entries(db: &Database, actor: &Actor, filter: &MoneyFilter) -> Result<Page<CashEntry>> {
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    context::read(db, actor, |session| {
        session.require("cash.view", Scope::Any)?;
        let (all, branches) = session.branches_with(&["cash.view"]);
        let (from, to) =
            session.optional_period(filter.date_from.as_deref(), filter.date_to.as_deref())?;
        let mut statement = session.connection().prepare(
            "SELECT e.id,strftime('%Y-%m-%d %H:%M',e.occurred_at,'localtime'),e.business_date,a.name,b.name,e.entry_type,
                    e.amount_minor,e.source_type,e.source_id,
                    COALESCE(p.doc_number,s.doc_number,d.doc_number,n.doc_number,''),
                    COALESCE(c.name,CASE WHEN p.id IS NOT NULL THEN 'Walk-in customer' END,v.name,NULLIF(d.payee,''),g.name,NULLIF(d.note,''),n.reason,''),
                    COALESCE(p.reference,s.reference,d.reference,''),COALESCE(u.display_name,'Unknown'),
                    EXISTS(SELECT 1 FROM cash_entry r WHERE r.business_id=e.business_id AND r.reverses_id=e.id)
             FROM cash_entry e
             JOIN money_account a ON a.business_id=e.business_id AND a.id=e.account_id
             JOIN branch b ON b.business_id=e.business_id AND b.id=e.branch_id
             LEFT JOIN payment p ON e.source_type='payment' AND p.business_id=e.business_id AND p.id=e.source_id
             LEFT JOIN customer c ON c.business_id=p.business_id AND c.id=p.customer_id
             LEFT JOIN supplier_payment s ON e.source_type='supplier_payment' AND s.business_id=e.business_id AND s.id=e.source_id
             LEFT JOIN supplier v ON v.business_id=s.business_id AND v.id=s.supplier_id
             LEFT JOIN cash_document d ON e.source_type='cash_document' AND d.business_id=e.business_id AND d.id=e.source_id
             LEFT JOIN expense_category g ON g.business_id=d.business_id AND g.id=d.category_id
             LEFT JOIN cash_count n ON e.source_type='cash_count' AND n.business_id=e.business_id AND n.id=e.source_id
             LEFT JOIN app_user u ON u.business_id=e.business_id AND u.id=e.actor_user_id
             WHERE e.business_id=?1 AND (?2 OR e.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR e.account_id=?4) AND (?5 IS NULL OR e.branch_id=?5) AND (?6 IS NULL OR e.entry_type=?6)
               AND (?7 IS NULL OR e.business_date>=?7) AND (?8 IS NULL OR e.business_date<=?8)
             ORDER BY e.rowid DESC LIMIT ?9 OFFSET ?10",
        )?;
        let mut rows = statement.query(params![
            session.business_id,
            all,
            branches,
            blank(&filter.account_id),
            blank(&filter.branch_id),
            blank(&filter.kind),
            from,
            to,
            i64::from(limit) + 1,
            i64::from(filter.offset.unwrap_or(0))
        ])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            items.push(CashEntry {
                id: row.get(0)?,
                local_time: row.get(1)?,
                business_date: row.get(2)?,
                account_name: row.get(3)?,
                branch_name: row.get(4)?,
                entry_type: row.get(5)?,
                amount: format_money(row.get(6)?, &session.currency)?,
                source_type: row.get(7)?,
                source_id: row.get(8)?,
                source_number: row.get(9)?,
                detail: row.get(10)?,
                reference: row.get(11)?,
                actor_name: row.get(12)?,
                is_reversed: row.get(13)?,
            });
        }
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(Page { items, has_more })
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionMovement {
    pub entry_type: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPosition {
    pub account_id: String,
    pub account_name: String,
    pub kind: String,
    pub branch_name: String,
    pub opening: String,
    pub money_in: String,
    pub money_out: String,
    pub closing: String,
    /// The same movements by type. Reversals are shown as their own type.
    pub movements: Vec<PositionMovement>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashPosition {
    pub date_from: String,
    pub date_to: String,
    pub currency: String,
    pub generated_at: String,
    pub accounts: Vec<AccountPosition>,
    pub opening: String,
    pub closing: String,
    /// Asked for but not approved, so not in any figure above.
    pub pending_expenses: String,
}

/// What each account held at the start and end of a period, and why it changed.
/// One day gives the daily position.
pub fn cash_position(
    db: &Database,
    actor: &Actor,
    date_from: &str,
    date_to: &str,
) -> Result<CashPosition> {
    context::read(db, actor, |session| {
        session.require("cash.view", Scope::Any)?;
        session.period(date_from, date_to)?;
        let (all, branches) = session.branches_with(&["cash.view"]);
        let money = |minor| format_money(minor, &session.currency);
        let mut statement = session.connection().prepare(
            "SELECT a.id,a.name,a.kind,b.name,
                    COALESCE((SELECT sum(amount_minor) FROM cash_entry e WHERE e.business_id=a.business_id AND e.account_id=a.id AND e.business_date<?4),0)
             FROM money_account a JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
             WHERE a.business_id=?1 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3)))
               AND (?5 IS NULL OR a.branch_id=?5 OR EXISTS(SELECT 1 FROM cash_entry e WHERE e.business_id=a.business_id AND e.account_id=a.id))
             ORDER BY lower(b.name),a.kind<>'cash',lower(a.name)",
        )?;
        let mut by_type = session.connection().prepare(
            "SELECT entry_type,sum(amount_minor),sum(max(amount_minor,0)),sum(min(amount_minor,0)) FROM cash_entry
             WHERE business_id=?1 AND account_id=?2 AND business_date BETWEEN ?3 AND ?4 GROUP BY entry_type ORDER BY entry_type",
        )?;
        let mut rows = statement.query(params![
            session.business_id,
            all,
            branches,
            date_from,
            session.money_branch()
        ])?;
        let (mut total_opening, mut total_closing) = (0_i64, 0_i64);
        let mut accounts = Vec::new();
        while let Some(row) = rows.next()? {
            let account_id: String = row.get(0)?;
            let opening: i64 = row.get(4)?;
            let (mut money_in, mut money_out) = (0_i64, 0_i64);
            let mut movements = Vec::new();
            let mut types =
                by_type.query(params![session.business_id, account_id, date_from, date_to])?;
            while let Some(kind) = types.next()? {
                money_in += kind.get::<_, i64>(2)?;
                money_out -= kind.get::<_, i64>(3)?;
                movements.push(PositionMovement {
                    entry_type: kind.get(0)?,
                    amount: money(kind.get(1)?)?,
                });
            }
            let closing = opening + money_in - money_out;
            total_opening += opening;
            total_closing += closing;
            accounts.push(AccountPosition {
                account_id,
                account_name: row.get(1)?,
                kind: row.get(2)?,
                branch_name: row.get(3)?,
                opening: money(opening)?,
                money_in: money(money_in)?,
                money_out: money(money_out)?,
                closing: money(closing)?,
                movements,
            });
        }
        let pending: i64 = session.connection().query_row(
            "SELECT COALESCE(sum(amount_minor),0) FROM cash_document WHERE business_id=?1 AND status='pending'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
            params![session.business_id, all, branches],
            |row| row.get(0),
        )?;
        Ok(CashPosition {
            date_from: date_from.to_owned(),
            date_to: date_to.to_owned(),
            currency: session.currency.clone(),
            generated_at: session.now.clone(),
            accounts,
            opening: money(total_opening)?,
            closing: money(total_closing)?,
            pending_expenses: money(pending)?,
        })
    })
}
