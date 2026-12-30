//! Checks that records agree with each other. Used by System Health, and by
//! backup and restore before a copy is trusted.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{audit, stock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheck {
    /// `database_file`, `linked_records`, or one of [`record_checks`].
    pub code: String,
    pub ok: bool,
}

/// What customers owe equals opening debts and sales, less returns and payments,
/// plus refunds.
const CUSTOMERS: &str = "
  SELECT NOT EXISTS(SELECT 1 FROM customer_debt WHERE business_id=?1 AND outstanding_minor<0)
     AND NOT EXISTS(SELECT 1 FROM customer_credit_balance WHERE business_id=?1 AND available_minor<0)
     AND COALESCE((SELECT sum(outstanding_minor) FROM customer_debt WHERE business_id=?1),0)
        -COALESCE((SELECT sum(available_minor) FROM customer_credit_balance WHERE business_id=?1),0)
       =COALESCE((SELECT sum(total_minor) FROM customer_debt WHERE business_id=?1 AND kind='opening'),0)
        +COALESCE((SELECT sum(total_minor) FROM sale WHERE business_id=?1 AND status='posted'),0)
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

/// Every payment, money record and accepted difference has exactly the cash
/// movement it should, and no cash account is below zero.
const CASH: &str = "
  SELECT NOT EXISTS(SELECT 1 FROM money_account_balance WHERE business_id=?1 AND kind='cash' AND balance_minor<0)
     AND NOT EXISTS(
       SELECT 1 FROM (
         SELECT 'payment' AS source,p.id AS id,CASE WHEN v.id IS NOT NULL THEN 0 WHEN p.direction='in' THEN p.amount_minor ELSE -p.amount_minor END AS amount
           FROM payment p LEFT JOIN payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id WHERE p.business_id=?1
         UNION ALL
         SELECT 'supplier_payment',p.id,CASE WHEN v.id IS NOT NULL THEN 0 WHEN p.direction='in' THEN p.amount_minor ELSE -p.amount_minor END
           FROM supplier_payment p LEFT JOIN supplier_payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id WHERE p.business_id=?1
         UNION ALL
         SELECT 'cash_document',d.id,CASE WHEN d.status<>'posted' OR d.doc_type='transfer' THEN 0
                WHEN d.doc_type IN ('opening','contribution') THEN d.amount_minor ELSE -d.amount_minor END
           FROM cash_document d WHERE d.business_id=?1
         UNION ALL
         SELECT 'cash_count',n.id,CASE n.status WHEN 'posted' THEN n.counted_minor-n.expected_minor ELSE 0 END
           FROM cash_count n WHERE n.business_id=?1) s
       WHERE s.amount<>COALESCE((SELECT sum(e.amount_minor) FROM cash_entry e
               WHERE e.business_id=?1 AND e.source_type=s.source AND e.source_id=s.id),0))";

/// `stock_ledger`, `customer_balances`, `supplier_balances`,
/// `cash_ledger` and `audit_history`.
pub fn record_checks(
    connection: &Connection,
    business_id: &str,
) -> rusqlite::Result<Vec<HealthCheck>> {
    let holds = |sql: &str| connection.query_row(sql, [business_id], |row| row.get::<_, bool>(0));
    Ok(vec![
        HealthCheck {
            code: "stock_ledger".into(),
            ok: stock::balance_mismatches(connection, business_id)? == 0,
        },
        HealthCheck {
            code: "customer_balances".into(),
            ok: holds(CUSTOMERS)?,
        },
        HealthCheck {
            code: "supplier_balances".into(),
            ok: holds(SUPPLIERS)?,
        },
        HealthCheck {
            code: "cash_ledger".into(),
            ok: holds(CASH)?,
        },
        HealthCheck {
            code: "audit_history".into(),
            ok: audit::verify_chain(connection, business_id)?.is_none(),
        },
    ])
}
