//! Checks that records agree with each other. Used by System Health, and by
//! backup and restore before a copy is trusted.

use rusqlite::Connection;
use serde::Serialize;

use crate::{audit, stock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheck {
    /// `database_file`, `linked_records`, or one of [`record_checks`].
    pub code: &'static str,
    pub ok: bool,
}

/// What customers owe equals sales less returns and payments, plus refunds.
const CUSTOMERS: &str = "
  SELECT NOT EXISTS(SELECT 1 FROM sale_balance WHERE business_id=?1 AND outstanding_minor<0)
     AND NOT EXISTS(SELECT 1 FROM customer_credit_balance WHERE business_id=?1 AND available_minor<0)
     AND COALESCE((SELECT sum(outstanding_minor) FROM sale_balance WHERE business_id=?1),0)
        -COALESCE((SELECT sum(available_minor) FROM customer_credit_balance WHERE business_id=?1),0)
       =COALESCE((SELECT sum(total_minor) FROM sale WHERE business_id=?1 AND status='posted'),0)
        -COALESCE((SELECT sum(total_minor) FROM sale_return WHERE business_id=?1),0)
        -COALESCE((SELECT sum(amount_minor) FROM payment p WHERE business_id=?1 AND direction='in'
            AND NOT EXISTS(SELECT 1 FROM payment_reversal v WHERE v.business_id=p.business_id AND v.payment_id=p.id)),0)
        +COALESCE((SELECT sum(amount_minor) FROM payment WHERE business_id=?1 AND direction='out'),0)";

/// What suppliers are owed equals invoices less credits and payments, plus money
/// back, and every invoice equals its lines.
const SUPPLIERS: &str = "
  SELECT NOT EXISTS(SELECT 1 FROM supplier_invoice_balance WHERE business_id=?1 AND outstanding_minor<0)
     AND NOT EXISTS(SELECT 1 FROM supplier_credit_balance WHERE business_id=?1 AND available_minor<0)
     AND NOT EXISTS(SELECT 1 FROM supplier_invoice i WHERE i.business_id=?1 AND i.total_minor<>COALESCE((
           SELECT sum(x.amount_minor) FROM supplier_invoice_line x WHERE x.business_id=i.business_id AND x.invoice_id=i.id),0))
     AND NOT EXISTS(SELECT 1 FROM goods_receipt_line_state WHERE business_id=?1
           AND (returned_base>qty_base OR invoiced_base+returned_uninvoiced_base>qty_base+damaged_base OR credited_minor>invoiced_minor))
     AND COALESCE((SELECT sum(outstanding_minor) FROM supplier_invoice_balance WHERE business_id=?1),0)
        -COALESCE((SELECT sum(available_minor) FROM supplier_credit_balance WHERE business_id=?1),0)
       =COALESCE((SELECT sum(total_minor) FROM supplier_invoice_balance WHERE business_id=?1),0)
        -COALESCE((SELECT sum(amount_minor) FROM supplier_credit WHERE business_id=?1),0)
        -COALESCE((SELECT sum(amount_minor) FROM supplier_payment p WHERE business_id=?1 AND direction='out'
            AND NOT EXISTS(SELECT 1 FROM supplier_payment_reversal v WHERE v.business_id=p.business_id AND v.payment_id=p.id)),0)
        +COALESCE((SELECT sum(amount_minor) FROM supplier_payment WHERE business_id=?1 AND direction='in'),0)";

/// `stock_ledger`, `customer_balances`, `supplier_balances` and `audit_history`.
pub fn record_checks(
    connection: &Connection,
    business_id: &str,
) -> rusqlite::Result<Vec<HealthCheck>> {
    let holds = |sql: &str| connection.query_row(sql, [business_id], |row| row.get::<_, bool>(0));
    Ok(vec![
        HealthCheck {
            code: "stock_ledger",
            ok: stock::balance_mismatches(connection, business_id)? == 0,
        },
        HealthCheck {
            code: "customer_balances",
            ok: holds(CUSTOMERS)?,
        },
        HealthCheck {
            code: "supplier_balances",
            ok: holds(SUPPLIERS)?,
        },
        HealthCheck {
            code: "audit_history",
            ok: audit::verify_chain(connection, business_id)?.is_none(),
        },
    ])
}
