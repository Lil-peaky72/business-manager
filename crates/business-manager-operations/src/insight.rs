//! Read-only figures for the dashboard, notifications, search and reports.
//!
//! Everything is worked out from posted records when asked for. A figure the
//! user may not see is left out, and a comparison without an earlier figure is
//! `None` rather than an invented percentage.

use std::collections::HashMap;

use bm_core::actor::Actor;
use business_manager_db::{Database, FOUND_SOUND};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::amounts::format_money;
use crate::context::{self, Scope, Session};
use crate::integrity::{self, HealthCheck};
use crate::stock::LOW_STOCK;
use crate::{OpsError, Result};

const TREND_DAYS: i64 = 30;

// Dashboard --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Figure {
    pub value: String,
    /// Signed, for example `12.5` or `-3`. `None` without a figure to compare with.
    pub change_percent: Option<String>,
    /// One value a day for the last 30 days, for the shape of a small chart only.
    pub trend: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleCount {
    pub role: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub today: String,
    pub currency: String,
    /// Posted sales less returns, this month to date, against the same days last month.
    pub sales_this_month: Option<Figure>,
    /// Products with stock at any location, against 30 days ago.
    pub products_in_stock: Option<Figure>,
    /// The owner and active employees, against 30 days ago.
    pub team: Option<Figure>,
    /// The team by position; the owner comes first.
    pub roles: Vec<RoleCount>,
    /// Staff roles, and how many of them have at least one permission.
    pub staff_roles: i64,
    pub staff_roles_with_permissions: i64,
}

fn percent(now: i64, before: i64) -> Option<String> {
    if before <= 0 {
        return None;
    }
    let change = i128::from(now) - i128::from(before);
    let tenths = (change.abs() * 2000 + i128::from(before)) / (2 * i128::from(before));
    let sign = if change < 0 && tenths > 0 { "-" } else { "" };
    Some(match tenths % 10 {
        0 => format!("{sign}{}", tenths / 10),
        rest => format!("{sign}{}.{rest}", tenths / 10),
    })
}

/// The last 30 calendar days, oldest first, ending today.
fn days(session: &Session<'_>) -> Result<Vec<String>> {
    let mut statement = session.connection().prepare(
        "WITH RECURSIVE d(n) AS (SELECT ?2-1 UNION ALL SELECT n-1 FROM d WHERE n>0)
         SELECT date(?1,'-'||n||' day') FROM d",
    )?;
    let rows = statement.query_map(params![session.today, TREND_DAYS], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Net sales by business date for the branches the user may see.
const NET_BY_DAY: &str = "
  SELECT business_date AS day,total_minor AS net FROM sale
    WHERE business_id=?1 AND status='posted' AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
  UNION ALL
  SELECT business_date,-total_minor FROM sale_return
    WHERE business_id=?1 AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))";

fn sales_figure(session: &Session<'_>, days: &[String]) -> Result<Figure> {
    let (all, branches) = session.branches_with(&["sale.view"]);
    let (this_month, last_month): (i64, i64) = session.connection().query_row(
        &format!(
            "WITH p AS (SELECT date(?4,'start of month') AS start),
                  q AS (SELECT date(start,'-1 month') AS from_day,
                               min(date(start,'-1 month','+'||(strftime('%d',?4)-1)||' day'),date(start,'-1 day')) AS to_day FROM p)
             SELECT COALESCE(sum(CASE WHEN day>=(SELECT start FROM p) THEN net END),0),
                    COALESCE(sum(CASE WHEN day BETWEEN (SELECT from_day FROM q) AND (SELECT to_day FROM q) THEN net END),0)
             FROM ({NET_BY_DAY}) WHERE day<=?4"
        ),
        params![session.business_id, all, branches, session.today],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut statement = session.connection().prepare(&format!(
        "SELECT day,sum(net) FROM ({NET_BY_DAY}) WHERE day>=?4 GROUP BY day"
    ))?;
    let by_day: HashMap<String, i64> = statement
        .query_map(
            params![session.business_id, all, branches, days[0]],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Figure {
        value: format_money(this_month, &session.currency)?,
        change_percent: percent(this_month, last_month),
        trend: days
            .iter()
            .map(|d| by_day.get(d).copied().unwrap_or(0))
            .collect(),
    })
}

fn stock_figure(session: &Session<'_>, days: &[String]) -> Result<Figure> {
    let (all, branches) = session.branches_with(&["stock.view"]);
    // From what is held now, back through the last days, so years of earlier
    // movements are not read.
    let mut held: HashMap<String, i64> = session
        .connection()
        .prepare(
            "SELECT s.product_id,sum(s.on_hand_base) FROM stock_balance s
             JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
             WHERE s.business_id=?1 AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))
             GROUP BY s.product_id",
        )?
        .query_map(params![session.business_id, all, branches], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut statement = session.connection().prepare(
        "SELECT business_date,product_id,sum(qty_base) FROM stock_movement
         WHERE business_id=?1 AND business_date>?4 AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
         GROUP BY business_date,product_id ORDER BY business_date DESC",
    )?;
    let changes = statement
        .query_map(
            params![session.business_id, all, branches, days[0]],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changes = changes.into_iter().peekable();
    let mut trend = Vec::with_capacity(days.len());
    for day in days.iter().rev() {
        while let Some((_, product, quantity)) = changes.next_if(|(date, _, _)| date > day) {
            *held.entry(product).or_default() -= quantity;
        }
        trend.push(held.values().filter(|q| **q > 0).count() as i64);
    }
    trend.reverse();
    let now = trend.last().copied().unwrap_or(0);
    Ok(Figure {
        value: now.to_string(),
        change_percent: percent(now, trend[0]),
        trend,
    })
}

/// The owner plus employees, unless the owner is also listed as an employee.
const TEAM: &str = "
  SELECT 'Owner' AS role,0 AS rank,u.created_at AS joined,NULL AS left_at
    FROM business b JOIN app_user u ON u.business_id=b.id AND u.id=b.owner_user_id WHERE b.id=?1
  UNION ALL
  SELECT COALESCE(NULLIF(trim(e.job_title),''),'Not set'),1,e.created_at,
         CASE e.status WHEN 'inactive' THEN e.updated_at END
    FROM employee e JOIN business b ON b.id=e.business_id
    WHERE e.business_id=?1 AND e.linked_user_id IS NOT b.owner_user_id";

fn team_figure(session: &Session<'_>, days: &[String]) -> Result<(Figure, Vec<RoleCount>)> {
    let mut statement = session.connection().prepare(&format!(
        "SELECT role,count(*) FROM ({TEAM}) WHERE left_at IS NULL GROUP BY rank,role ORDER BY rank,count(*) DESC,role"
    ))?;
    let roles = statement
        .query_map([&session.business_id], |row| {
            Ok(RoleCount {
                role: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut count = session.connection().prepare(&format!(
        "SELECT count(*) FROM ({TEAM}) WHERE date(joined,'localtime')<=?2
           AND (left_at IS NULL OR date(left_at,'localtime')>?2)"
    ))?;
    let trend = days
        .iter()
        .map(|day| count.query_row(params![session.business_id, day], |row| row.get(0)))
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    let now: i64 = roles.iter().map(|r| r.count).sum();
    Ok((
        Figure {
            value: now.to_string(),
            change_percent: percent(now, trend[0]),
            trend,
        },
        roles,
    ))
}

pub fn dashboard(db: &Database, actor: &Actor) -> Result<Dashboard> {
    context::read(db, actor, |session| {
        let days = days(session)?;
        let sales = session
            .allows("sale.view", Scope::Any)
            .then(|| sales_figure(session, &days))
            .transpose()?;
        let products = session
            .allows("stock.view", Scope::Any)
            .then(|| stock_figure(session, &days))
            .transpose()?;
        let team = session
            .allows("employee.view", Scope::Business)
            .then(|| team_figure(session, &days))
            .transpose()?;
        let (staff_roles, staff_roles_with_permissions) = session.connection().query_row(
            "SELECT count(*),COALESCE(sum(EXISTS(SELECT 1 FROM role_permission p WHERE p.business_id=r.business_id AND p.role_id=r.id)),0)
             FROM role r WHERE r.business_id=?1 AND r.is_system=0",
            [&session.business_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (team, roles) =
            team.map_or((None, Vec::new()), |(figure, roles)| (Some(figure), roles));
        Ok(Dashboard {
            today: session.today.clone(),
            currency: session.currency.clone(),
            sales_this_month: sales,
            products_in_stock: products,
            team,
            roles,
            staff_roles,
            staff_roles_with_permissions,
        })
    })
}

// System health ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    /// Share of the checks that passed.
    pub percent: String,
    pub checks: Vec<HealthCheck>,
    /// UTC.
    pub checked_at: String,
}

const LAST_HEALTH: &str = "health.last";

/// Runs the checks now. With years of records this takes a while, so the host
/// gives it a second connection and keeps the outcome with [`save_health`].
pub fn check_health(db: &Database) -> Result<Health> {
    let file = db.integrity_check()?;
    let file_ok =
        file.integrity_messages.len() == 1 && file.integrity_messages[0].eq_ignore_ascii_case("ok");
    let mut checks = vec![
        HealthCheck {
            code: "database_file".into(),
            ok: file_ok,
        },
        HealthCheck {
            code: "linked_records".into(),
            ok: file.foreign_key_violations == 0,
        },
    ];
    let (checked_at, records) = db.read(|c| {
        let (now, business): (String, String) = c.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now'),id FROM business LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((now, integrity::record_checks(c, &business)?))
    })?;
    checks.extend(records);
    let passed = checks.iter().filter(|c| c.ok).count();
    Ok(Health {
        percent: (passed * 100 / checks.len()).to_string(),
        checks,
        checked_at,
    })
}

/// The checks for anyone who is signed in, made now.
pub fn system_health(db: &Database, actor: &Actor) -> Result<Health> {
    context::read(db, actor, |_| Ok(()))?;
    check_health(db)
}

/// Keeps the outcome for the dashboard.
pub fn save_health(db: &mut Database, health: &Health) -> Result<()> {
    let text = serde_json::to_string(health).map_err(|e| OpsError::Storage(e.to_string()))?;
    db.replicate(|tx| {
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,?3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            params![LAST_HEALTH, text, health.checked_at],
        )?;
        // A sound file need not be checked again at the next start. A damaged
        // one must be, and then the program offers a backup.
        let sound = health
            .checks
            .iter()
            .filter(|c| ["database_file", "linked_records"].contains(&c.code.as_str()))
            .all(|c| c.ok);
        tx.execute(
            "INSERT INTO app_meta(key,value,updated_at) VALUES (?1,?2,?3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            params![
                FOUND_SOUND,
                if sound {
                    health.checked_at.as_str()
                } else {
                    ""
                },
                health.checked_at
            ],
        )?;
        Ok(())
    })
}

/// The last outcome, with the time it was found. `None` before the first check.
pub fn last_health(db: &Database, actor: &Actor) -> Result<Option<Health>> {
    context::read(db, actor, |session| {
        let text: Option<String> = session
            .connection()
            .query_row(
                "SELECT value FROM app_meta WHERE key=?1",
                [LAST_HEALTH],
                |row| row.get(0),
            )
            .optional()?;
        Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
    })
}

/// Whether a day has passed since the last check, or its time makes no sense.
pub fn health_is_due(db: &Database) -> Result<bool> {
    Ok(db.read(|c| {
        c.query_row(
            "SELECT EXISTS(SELECT 1 FROM business) AND NOT EXISTS(SELECT 1 FROM app_meta WHERE key=?1
               AND updated_at BETWEEN strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 day') AND strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            [LAST_HEALTH],
            |row| row.get(0),
        )
    })?)
}

// Notifications ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    /// `stock_approvals`, `transfers_in_transit`, `sale_drafts`, `out_of_stock`,
    /// `over_credit_limit`, `purchase_approvals`, `supplier_bills_overdue`,
    /// `expense_approvals`, `cash_differences`, `backup_due` and `no_backup` (owner only),
    /// `low_stock` or `denied_attempts`.
    pub kind: &'static str,
    pub count: i64,
}

/// Things that need someone's attention now. An entry disappears once dealt with.
pub fn alerts(db: &Database, actor: &Actor) -> Result<Vec<Alert>> {
    const QUERIES: [(&str, &[&str], &str); 13] = [
        (
            "stock_approvals",
            &["stock.adjust.approve"],
            "SELECT count(*) FROM stock_document WHERE business_id=?1 AND status='pending'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "transfers_in_transit",
            &["stock.transfer"],
            "SELECT count(*) FROM stock_transfer t JOIN location l ON l.business_id=t.business_id AND l.id=t.to_location_id
             WHERE t.business_id=?1 AND t.status='in_transit' AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "sale_drafts",
            &["sale.create", "sale.post"],
            "SELECT count(*) FROM sale WHERE business_id=?1 AND status='draft'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "out_of_stock",
            &["stock.view"],
            "SELECT count(*) FROM (SELECT s.product_id FROM stock_balance s
               JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
               JOIN product p ON p.business_id=s.business_id AND p.id=s.product_id AND p.is_active=1
               WHERE s.business_id=?1 AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3)))
               GROUP BY s.product_id HAVING sum(s.on_hand_base)=0)",
        ),
        (
            "low_stock",
            &["stock.view"],
            "",
        ),
        (
            "over_credit_limit",
            &["customer.credit.configure"],
            "SELECT count(*) FROM customer c WHERE c.business_id=?1 AND (?2 OR ?3='[]') AND c.credit_limit_minor IS NOT NULL
               AND c.credit_limit_minor<COALESCE((SELECT sum(outstanding_minor) FROM customer_debt b
                     WHERE b.business_id=c.business_id AND b.customer_id=c.id),0)
                   -COALESCE((SELECT sum(available_minor) FROM customer_credit_balance k
                     WHERE k.business_id=c.business_id AND k.customer_id=c.id),0)",
        ),
        (
            "purchase_approvals",
            &["purchase.approve"],
            "SELECT count(*) FROM purchase_order WHERE business_id=?1 AND status='draft'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "supplier_bills_overdue",
            &["supplier_payment.record"],
            "SELECT count(*) FROM supplier_invoice_balance b JOIN supplier_invoice i ON i.business_id=b.business_id AND i.id=b.invoice_id
             WHERE b.business_id=?1 AND b.outstanding_minor>0 AND i.due_date<date('now','localtime')
               AND (?2 OR b.branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "expense_approvals",
            &["expense.approve"],
            "SELECT count(*) FROM cash_document WHERE business_id=?1 AND status='pending'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        (
            "cash_differences",
            &["cash.adjust.approve"],
            "SELECT count(*) FROM cash_count WHERE business_id=?1 AND status='pending'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))",
        ),
        // Held by nobody but the owner, who may do everything.
        (
            "backup_due",
            &["owner"],
            "SELECT count(*) FROM backup_setting s WHERE s.business_id=?1 AND s.every_days IS NOT NULL AND ?2 AND ?3 IS NOT NULL
               AND COALESCE((SELECT max(created_at) FROM backup_record r WHERE r.business_id=s.business_id),s.updated_at)
                   <strftime('%Y-%m-%dT%H:%M:%fZ','now','-'||s.every_days||' days')",
        ),
        (
            "no_backup",
            &["owner"],
            "SELECT count(*) FROM (SELECT 1 FROM sale WHERE business_id=?1 AND status='posted' AND ?2 AND ?3 IS NOT NULL
               AND NOT (EXISTS(SELECT 1 FROM backup_setting WHERE business_id=?1) AND EXISTS(SELECT 1 FROM recovery_key WHERE business_id=?1 AND confirmed_at IS NOT NULL)) LIMIT 1)",
        ),
        (
            "denied_attempts",
            &["audit.view"],
            "SELECT count(*) FROM audit_log WHERE business_id=?1 AND action='access.denied'
               AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
               AND occurred_at>=strftime('%Y-%m-%dT%H:%M:%fZ','now','-7 days')",
        ),
    ];
    context::read(db, actor, |session| {
        let mut alerts = Vec::new();
        for (kind, permissions, sql) in QUERIES {
            let (all, branches) = session.branches_with(permissions);
            if !all && branches == "[]" {
                continue;
            }
            // Products that ran out completely are already counted as out of stock.
            let low = format!("SELECT count(*) FROM ({LOW_STOCK}) WHERE on_hand>0");
            let count: i64 = session.connection().query_row(
                if kind == "low_stock" { &low } else { sql },
                params![session.business_id, all, branches],
                |row| row.get(0),
            )?;
            if count > 0 {
                alerts.push(Alert { kind, count });
            }
        }
        Ok(alerts)
    })
}

// Search ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// `product`, `customer`, `supplier`, `sale` or `employee`.
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub detail: String,
}

/// Up to five matches of each kind the user may see. Needs two characters.
pub fn search(db: &Database, actor: &Actor, query: &str) -> Result<Vec<Hit>> {
    const QUERIES: [(&str, &[&str], &str); 5] = [
        (
            "product",
            &["product.view"],
            "SELECT id,name,sku FROM product WHERE business_id=?1 AND (?2 OR ?3<>'[]')
               AND (instr(lower(name),?4)>0 OR instr(lower(sku),?4)>0) ORDER BY is_active DESC,lower(name),id LIMIT 5",
        ),
        (
            "customer",
            &["customer.view"],
            "SELECT id,name,phone FROM customer WHERE business_id=?1 AND (?2 OR ?3<>'[]')
               AND (instr(lower(name),?4)>0 OR instr(lower(phone),?4)>0) ORDER BY is_active DESC,lower(name),id LIMIT 5",
        ),
        (
            "supplier",
            &["supplier.view"],
            "SELECT id,name,phone FROM supplier WHERE business_id=?1 AND (?2 OR ?3<>'[]')
               AND (instr(lower(name),?4)>0 OR instr(lower(phone),?4)>0) ORDER BY is_active DESC,lower(name),id LIMIT 5",
        ),
        (
            "sale",
            &["sale.view"],
            "SELECT id,doc_number,COALESCE(NULLIF(customer_name,''),'Walk-in customer')||' · '||business_date FROM sale
             WHERE business_id=?1 AND status='posted' AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
               AND (instr(lower(doc_number),?4)>0 OR instr(lower(customer_name),?4)>0) ORDER BY closed_at DESC,rowid DESC LIMIT 5",
        ),
        (
            "employee",
            &["employee.view"],
            "SELECT id,full_name,employee_number||COALESCE(' · '||job_title,'') FROM employee
             WHERE business_id=?1 AND (?2 OR home_branch_id IN (SELECT value FROM json_each(?3)))
               AND (instr(lower(full_name),?4)>0 OR instr(lower(employee_number),?4)>0
                 OR instr(lower(COALESCE(job_title,'')),?4)>0) ORDER BY status,lower(full_name),id LIMIT 5",
        ),
    ];
    let query = query.trim().to_lowercase();
    if query.chars().count() > 80 {
        return Err(OpsError::invalid("query", "Search for fewer words."));
    }
    context::read(db, actor, |session| {
        let mut hits = Vec::new();
        if query.chars().count() < 2 {
            return Ok(hits);
        }
        for (kind, permissions, sql) in QUERIES {
            let (all, branches) = session.branches_with(permissions);
            if !all && branches == "[]" {
                continue;
            }
            let mut statement = session.connection().prepare(sql)?;
            let rows =
                statement.query_map(params![session.business_id, all, branches, query], |row| {
                    Ok(Hit {
                        kind,
                        id: row.get(0)?,
                        title: row.get(1)?,
                        detail: row.get(2)?,
                    })
                })?;
            for hit in rows {
                hits.push(hit?);
            }
        }
        Ok(hits)
    })
}

// Sales report -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDay {
    pub date: String,
    pub sales: i64,
    pub sold: String,
    pub returned: String,
    pub net: String,
    /// `net` in minor units, for drawing a chart only.
    pub net_minor: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportProduct {
    pub sku: String,
    pub product_name: String,
    pub net: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportMethod {
    pub method: String,
    pub received: String,
    pub refunded: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesReport {
    pub date_from: String,
    pub date_to: String,
    pub currency: String,
    /// UTC.
    pub generated_at: String,
    pub sales: i64,
    pub sold: String,
    pub discounts: String,
    pub returned: String,
    /// Sold less returned.
    pub net: String,
    /// Payments received in the period less those reversed since.
    pub received: String,
    pub refunded: String,
    /// Owed now on sales made in the period.
    pub still_owed: String,
    pub days: Vec<ReportDay>,
    /// Best sellers by net value, at most 20.
    pub products: Vec<ReportProduct>,
    pub methods: Vec<ReportMethod>,
}

/// What was sold, returned and paid between two dates, both included.
pub fn sales_report(
    db: &Database,
    actor: &Actor,
    date_from: &str,
    date_to: &str,
) -> Result<SalesReport> {
    context::read(db, actor, |session| {
        session.require("sale.view", Scope::Any)?;
        let (from, to) = (date_from.trim(), date_to.trim());
        session.period(from, to)?;
        let (all, branches) = session.branches_with(&["sale.view"]);
        let connection = session.connection();
        let money = |minor| format_money(minor, &session.currency);
        let scope = params![session.business_id, all, branches, from, to];

        let (count, sold, discounts, still_owed): (i64, i64, i64, i64) = connection.query_row(
            "SELECT count(*),COALESCE(sum(s.total_minor),0),COALESCE(sum(s.discount_minor),0),COALESCE(sum(b.outstanding_minor),0)
             FROM sale s JOIN sale_balance b ON b.business_id=s.business_id AND b.sale_id=s.id
             WHERE s.business_id=?1 AND (?2 OR s.branch_id IN (SELECT value FROM json_each(?3)))
               AND s.business_date BETWEEN ?4 AND ?5",
            scope,
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;

        let mut statement = connection.prepare(
            "SELECT day,sum(n),sum(sold),sum(returned) FROM (
               SELECT business_date AS day,1 AS n,total_minor AS sold,0 AS returned FROM sale
                 WHERE business_id=?1 AND status='posted' AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
               UNION ALL
               SELECT business_date,0,0,total_minor FROM sale_return
                 WHERE business_id=?1 AND (?2 OR branch_id IN (SELECT value FROM json_each(?3))))
             WHERE day BETWEEN ?4 AND ?5 GROUP BY day ORDER BY day",
        )?;
        let mut rows = statement.query(scope)?;
        let (mut days, mut returned_total) = (Vec::new(), 0_i64);
        while let Some(row) = rows.next()? {
            let (sold, returned): (i64, i64) = (row.get(2)?, row.get(3)?);
            returned_total += returned;
            days.push(ReportDay {
                date: row.get(0)?,
                sales: row.get(1)?,
                sold: money(sold)?,
                returned: money(returned)?,
                net: money(sold - returned)?,
                net_minor: sold - returned,
            });
        }

        let mut statement = connection.prepare(
            "SELECT p.sku,p.name,sum(v) AS net FROM (
               SELECT n.product_id AS product_id,n.line_total_minor AS v FROM sale_line n
                 JOIN sale s ON s.business_id=n.business_id AND s.id=n.sale_id AND s.status='posted'
                 WHERE n.business_id=?1 AND (?2 OR s.branch_id IN (SELECT value FROM json_each(?3)))
                   AND s.business_date BETWEEN ?4 AND ?5
               UNION ALL
               SELECT n.product_id,-x.value_minor FROM sale_return_line x
                 JOIN sale_return r ON r.business_id=x.business_id AND r.id=x.return_id
                 JOIN sale_line n ON n.business_id=x.business_id AND n.id=x.sale_line_id
                 WHERE x.business_id=?1 AND (?2 OR r.branch_id IN (SELECT value FROM json_each(?3)))
                   AND r.business_date BETWEEN ?4 AND ?5
             ) t JOIN product p ON p.business_id=?1 AND p.id=t.product_id
             GROUP BY p.id ORDER BY net DESC,lower(p.name) LIMIT 20",
        )?;
        let mut rows = statement.query(scope)?;
        let mut products = Vec::new();
        while let Some(row) = rows.next()? {
            products.push(ReportProduct {
                sku: row.get(0)?,
                product_name: row.get(1)?,
                net: money(row.get(2)?)?,
            });
        }

        let mut statement = connection.prepare(
            "SELECT method,COALESCE(sum(CASE direction WHEN 'in' THEN amount_minor END),0),
                    COALESCE(sum(CASE direction WHEN 'out' THEN amount_minor END),0)
             FROM payment p WHERE business_id=?1 AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
               AND business_date BETWEEN ?4 AND ?5
               AND NOT EXISTS(SELECT 1 FROM payment_reversal v WHERE v.business_id=p.business_id AND v.payment_id=p.id)
             GROUP BY method ORDER BY method",
        )?;
        let mut rows = statement.query(scope)?;
        let (mut methods, mut received_total, mut refunded_total) = (Vec::new(), 0_i64, 0_i64);
        while let Some(row) = rows.next()? {
            let (received, refunded): (i64, i64) = (row.get(1)?, row.get(2)?);
            received_total += received;
            refunded_total += refunded;
            methods.push(ReportMethod {
                method: row.get(0)?,
                received: money(received)?,
                refunded: money(refunded)?,
            });
        }

        Ok(SalesReport {
            date_from: from.to_owned(),
            date_to: to.to_owned(),
            currency: session.currency.clone(),
            generated_at: session.now.clone(),
            sales: count,
            sold: money(sold)?,
            discounts: money(discounts)?,
            returned: money(returned_total)?,
            net: money(sold - returned_total)?,
            received: money(received_total)?,
            refunded: money(refunded_total)?,
            still_owed: money(still_owed)?,
            days,
            products,
            methods,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn percentages_are_exact_or_absent() {
        assert_eq!(percent(1125, 1000).as_deref(), Some("12.5"));
        assert_eq!(percent(2, 3).as_deref(), Some("-33.3"));
        assert_eq!(percent(5, 5).as_deref(), Some("0"));
        assert_eq!(percent(100_000, 100_001).as_deref(), Some("0"));
        assert_eq!(percent(5, 0), None);
        assert_eq!(percent(5, -1), None);
    }
}
