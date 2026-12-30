//! All records of the business in one workbook, a sheet for each subject.

use std::path::Path;

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::{OpsError, context};
use rusqlite::types::ValueRef;
use rust_xlsxwriter::Workbook;
use serde::Serialize;

use crate::write::{self, Looks, ROWS_PER_SHEET, excel};
use crate::{Result, failed};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub sheets: usize,
    pub rows: usize,
}

/// How a column of the query is shown.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    Text,
    Money,
    /// Followed by a hidden column with the number of decimals.
    Quantity,
    Count,
    /// A decimal kept as text, exactly as it was typed.
    Number,
    /// A calendar day, or a moment in UTC that the query turned into local time.
    When,
}
use Is::{Count, Money, Number, Quantity, Text, When};

struct Sheet {
    name: &'static str,
    about: &'static str,
    columns: &'static [(&'static str, Is, u8)],
    sql: &'static str,
}

const SHEETS: [Sheet; 23] = [
    Sheet {
        name: "Products",
        about: "Every product, what is in stock everywhere together, and the usual price of one unit.",
        columns: &[
            ("Code", Text, 14), ("Name", Text, 34), ("Category", Text, 20), ("Unit", Text, 10), ("Barcode", Text, 16),
            ("In stock", Quantity, 12), ("Selling price", Money, 14), ("Reorder at", Quantity, 12), ("Active", Text, 8), ("Note", Text, 30),
        ],
        sql: "SELECT p.sku,p.name,c.name,u.name,x.barcode,
                     COALESCE((SELECT sum(s.on_hand_base) FROM stock_balance s WHERE s.business_id=p.business_id AND s.product_id=p.id),0),p.qty_scale,
                     (SELECT r.unit_price_minor FROM price r WHERE r.business_id=p.business_id AND r.product_unit_id=x.id AND r.status='active'
                        AND r.min_qty_base=1 AND r.valid_from<=date('now','localtime') AND COALESCE(r.valid_to,'9999-12-31')>=date('now','localtime')
                        ORDER BY r.valid_from DESC LIMIT 1),
                     p.reorder_base,p.qty_scale,CASE WHEN p.is_active THEN 'yes' ELSE 'no' END,p.description
              FROM product p JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
              LEFT JOIN category c ON c.business_id=p.business_id AND c.id=p.category_id
              LEFT JOIN product_unit x ON x.business_id=p.business_id AND x.product_id=p.id AND x.is_base=1 AND x.is_active=1
              WHERE p.business_id=?1 ORDER BY lower(p.name),p.sku",
    },
    Sheet {
        name: "Packs",
        about: "The units each product is bought and sold in.",
        columns: &[
            ("Code", Text, 14), ("Product", Text, 34), ("Unit", Text, 12), ("Holds", Text, 16), ("Barcode", Text, 16),
            ("For sale", Text, 9), ("For buying", Text, 11), ("Active", Text, 8),
        ],
        sql: "SELECT p.sku,p.name,u.name,CASE WHEN x.factor_den=1 THEN x.factor_num ELSE x.factor_num||'/'||x.factor_den END||' '||b.symbol,x.barcode,
                     CASE WHEN x.for_sale THEN 'yes' ELSE 'no' END,CASE WHEN x.for_purchase THEN 'yes' ELSE 'no' END,CASE WHEN x.is_active THEN 'yes' ELSE 'no' END
              FROM product_unit x JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
              JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id JOIN unit b ON b.business_id=p.business_id AND b.id=p.base_unit_id
              WHERE x.business_id=?1 ORDER BY lower(p.name),p.sku,x.is_base DESC",
    },
    Sheet {
        name: "Prices",
        about: "Every price that was ever set.",
        columns: &[
            ("Code", Text, 14), ("Product", Text, 34), ("Unit", Text, 12), ("From quantity", Quantity, 13), ("Price", Money, 14),
            ("From", When, 12), ("Until", When, 12), ("State", Text, 11), ("Set by", Text, 20),
        ],
        sql: "SELECT p.sku,p.name,u.name,CASE WHEN r.min_qty_base>1 THEN r.min_qty_base END,p.qty_scale,r.unit_price_minor,r.valid_from,r.valid_to,r.status,a.display_name
              FROM price r JOIN product_unit x ON x.business_id=r.business_id AND x.id=r.product_unit_id
              JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
              LEFT JOIN app_user a ON a.business_id=r.business_id AND a.id=r.created_by
              WHERE r.business_id=?1 ORDER BY lower(p.name),p.sku,u.name,r.valid_from,r.rowid",
    },
    Sheet {
        name: "Stock",
        about: "What is at each location now.",
        columns: &[("Branch", Text, 18), ("Location", Text, 20), ("Code", Text, 14), ("Product", Text, 34), ("In stock", Quantity, 12), ("Unit", Text, 10)],
        sql: "SELECT b.name,l.name,p.sku,p.name,s.on_hand_base,p.qty_scale,u.name
              FROM stock_balance s JOIN location l ON l.business_id=s.business_id AND l.id=s.location_id
              JOIN branch b ON b.business_id=l.business_id AND b.id=l.branch_id JOIN product p ON p.business_id=s.business_id AND p.id=s.product_id
              JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
              WHERE s.business_id=?1 ORDER BY b.name,l.name,lower(p.name)",
    },
    Sheet {
        name: "Customers",
        about: "Every customer and what they owe now.",
        columns: &[
            ("Name", Text, 30), ("Phone", Text, 16), ("They owe", Money, 14), ("Credit they hold", Money, 16), ("May buy on credit", Text, 16),
            ("Credit limit", Money, 14), ("Active", Text, 8), ("Note", Text, 30),
        ],
        sql: "SELECT c.name,c.phone,COALESCE((SELECT sum(d.outstanding_minor) FROM customer_debt d WHERE d.business_id=c.business_id AND d.customer_id=c.id),0),
                     COALESCE((SELECT sum(k.available_minor) FROM customer_credit_balance k WHERE k.business_id=c.business_id AND k.customer_id=c.id),0),
                     CASE WHEN c.credit_allowed THEN 'yes' ELSE 'no' END,c.credit_limit_minor,CASE WHEN c.is_active THEN 'yes' ELSE 'no' END,c.note
              FROM customer c WHERE c.business_id=?1 ORDER BY lower(c.name),c.phone",
    },
    Sheet {
        name: "Customer debts",
        about: "Every sale and opening debt that is not fully paid.",
        columns: &[
            ("Customer", Text, 30), ("Phone", Text, 16), ("Number", Text, 18), ("What", Text, 14), ("Since", When, 12), ("Branch", Text, 18),
            ("Amount", Money, 14), ("Still owed", Money, 14),
        ],
        sql: "SELECT c.name,c.phone,d.doc_number,CASE d.kind WHEN 'opening' THEN 'Opening debt' ELSE 'Sale' END,d.business_date,b.name,d.total_minor,d.outstanding_minor
              FROM customer_debt d JOIN customer c ON c.business_id=d.business_id AND c.id=d.customer_id
              JOIN branch b ON b.business_id=d.business_id AND b.id=d.branch_id
              WHERE d.business_id=?1 AND d.outstanding_minor>0 ORDER BY lower(c.name),d.business_date",
    },
    Sheet {
        name: "Sales",
        about: "Every completed sale. Its products are on the next sheet.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("Branch", Text, 18), ("Customer", Text, 28), ("Sold by", Text, 20), ("Discount", Money, 12),
            ("Total", Money, 14), ("Returned", Money, 12), ("Still owed", Money, 14), ("Note", Text, 28),
        ],
        sql: "SELECT s.doc_number,s.business_date,b.name,COALESCE(NULLIF(s.customer_name,''),'Walk-in customer'),u.display_name,s.discount_minor,s.total_minor,
                     COALESCE((SELECT sum(r.total_minor) FROM sale_return r WHERE r.business_id=s.business_id AND r.sale_id=s.id),0),
                     (SELECT o.outstanding_minor FROM sale_balance o WHERE o.business_id=s.business_id AND o.sale_id=s.id),s.note
              FROM sale s JOIN branch b ON b.business_id=s.business_id AND b.id=s.branch_id
              LEFT JOIN app_user u ON u.business_id=s.business_id AND u.id=s.closed_by
              WHERE s.business_id=?1 AND s.status='posted' ORDER BY s.rowid",
    },
    Sheet {
        name: "Products sold",
        about: "Each product on each sale.",
        columns: &[
            ("Sale", Text, 18), ("Date", When, 12), ("Code", Text, 14), ("Product", Text, 34), ("Quantity", Number, 10), ("Unit", Text, 10),
            ("Price", Money, 14), ("Discount", Money, 12), ("Total", Money, 14),
        ],
        sql: "SELECT s.doc_number,s.business_date,l.sku,l.product_name,l.entered_qty,l.unit_name,l.unit_price_minor,l.discount_minor,l.line_total_minor
              FROM sale s JOIN sale_line l ON l.business_id=s.business_id AND l.sale_id=s.id
              WHERE s.business_id=?1 AND s.status='posted' ORDER BY s.rowid,l.line_no",
    },
    Sheet {
        name: "Returns",
        about: "Goods customers brought back.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("Sale", Text, 18), ("Customer", Text, 28), ("Code", Text, 14), ("Product", Text, 34),
            ("Quantity", Number, 10), ("Value", Money, 14), ("Reason", Text, 28), ("Recorded by", Text, 20),
        ],
        sql: "SELECT r.doc_number,r.business_date,s.doc_number,COALESCE(NULLIF(s.customer_name,''),'Walk-in customer'),l.sku,l.product_name,x.entered_qty,x.value_minor,r.reason,u.display_name
              FROM sale_return r JOIN sale s ON s.business_id=r.business_id AND s.id=r.sale_id
              JOIN sale_return_line x ON x.business_id=r.business_id AND x.return_id=r.id
              JOIN sale_line l ON l.business_id=x.business_id AND l.id=x.sale_line_id
              LEFT JOIN app_user u ON u.business_id=r.business_id AND u.id=r.created_by
              WHERE r.business_id=?1 ORDER BY r.rowid,x.rowid",
    },
    Sheet {
        name: "Customer payments",
        about: "Money from customers, and refunds with a minus.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("Branch", Text, 18), ("Customer", Text, 28), ("How", Text, 13), ("Reference", Text, 18),
            ("Amount", Money, 14), ("Reversed because", Text, 26), ("Recorded by", Text, 20), ("Note", Text, 28),
        ],
        sql: "SELECT p.doc_number,p.business_date,b.name,COALESCE(c.name,'Walk-in customer'),replace(p.method,'_',' '),p.reference,
                     CASE p.direction WHEN 'in' THEN p.amount_minor ELSE -p.amount_minor END,v.reason,u.display_name,p.note
              FROM payment p JOIN branch b ON b.business_id=p.business_id AND b.id=p.branch_id
              LEFT JOIN customer c ON c.business_id=p.business_id AND c.id=p.customer_id
              LEFT JOIN payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id
              LEFT JOIN app_user u ON u.business_id=p.business_id AND u.id=p.created_by
              WHERE p.business_id=?1 ORDER BY p.rowid",
    },
    Sheet {
        name: "Suppliers",
        about: "Every supplier and what the business owes them now.",
        columns: &[
            ("Name", Text, 30), ("Phone", Text, 16), ("Email", Text, 26), ("Address", Text, 28), ("Tax number", Text, 16), ("We owe", Money, 14),
            ("Credit we hold", Money, 14), ("Days to pay", Count, 11), ("Payment details", Text, 28), ("Active", Text, 8), ("Note", Text, 28),
        ],
        sql: "SELECT s.name,s.phone,s.email,s.address,s.tax_number,
                     COALESCE((SELECT sum(o.outstanding_minor) FROM supplier_invoice_balance o WHERE o.business_id=s.business_id AND o.supplier_id=s.id),0),
                     COALESCE((SELECT sum(k.available_minor) FROM supplier_credit_balance k WHERE k.business_id=s.business_id AND k.supplier_id=s.id),0),
                     s.payment_terms_days,s.payment_details,CASE WHEN s.is_active THEN 'yes' ELSE 'no' END,s.note
              FROM supplier s WHERE s.business_id=?1 ORDER BY lower(s.name),s.phone",
    },
    Sheet {
        name: "Purchase orders",
        about: "Each product on each order to a supplier.",
        columns: &[
            ("Order", Text, 18), ("Date", When, 12), ("Supplier", Text, 28), ("State", Text, 11), ("Code", Text, 14), ("Product", Text, 34),
            ("Quantity", Number, 10), ("Unit", Text, 10), ("Cost", Money, 14), ("Total", Money, 14),
        ],
        sql: "SELECT o.doc_number,o.business_date,s.name,o.status,p.sku,p.name,l.entered_qty,l.unit_name,l.unit_cost_minor,l.line_total_minor
              FROM purchase_order o JOIN supplier s ON s.business_id=o.business_id AND s.id=o.supplier_id
              JOIN purchase_order_line l ON l.business_id=o.business_id AND l.order_id=o.id
              JOIN product p ON p.business_id=l.business_id AND p.id=l.product_id
              WHERE o.business_id=?1 ORDER BY o.rowid,l.line_no",
    },
    Sheet {
        name: "Deliveries",
        about: "Each product a supplier delivered.",
        columns: &[
            ("Delivery", Text, 18), ("Date", When, 12), ("Supplier", Text, 28), ("Location", Text, 20), ("Code", Text, 14), ("Product", Text, 34),
            ("Delivered", Number, 10), ("Unit", Text, 10), ("Into stock", Quantity, 11), ("Damaged", Quantity, 10), ("Cost", Money, 14), ("Reversed because", Text, 26),
        ],
        sql: "SELECT r.doc_number,r.business_date,s.name,l.name,p.sku,p.name,n.entered_qty,n.unit_name,n.qty_base,p.qty_scale,n.damaged_base,p.qty_scale,n.unit_cost_minor,v.reason
              FROM goods_receipt r JOIN supplier s ON s.business_id=r.business_id AND s.id=r.supplier_id
              JOIN location l ON l.business_id=r.business_id AND l.id=r.location_id
              JOIN goods_receipt_line n ON n.business_id=r.business_id AND n.receipt_id=r.id
              JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
              LEFT JOIN goods_receipt_reversal v ON v.business_id=r.business_id AND v.receipt_id=r.id
              WHERE r.business_id=?1 ORDER BY r.rowid,n.line_no",
    },
    Sheet {
        name: "Supplier invoices",
        about: "What suppliers charged, and debts from before this program.",
        columns: &[
            ("Number", Text, 18), ("Invoice date", When, 12), ("Supplier", Text, 28), ("Their number", Text, 18), ("What", Text, 14), ("Due", When, 12),
            ("Total", Money, 14), ("Still owed", Money, 14), ("Reversed because", Text, 26), ("Note", Text, 28),
        ],
        sql: "SELECT i.doc_number,i.invoice_date,s.name,i.supplier_reference,CASE WHEN i.is_opening THEN 'Opening debt' ELSE 'Invoice' END,i.due_date,i.total_minor,
                     COALESCE(o.outstanding_minor,0),v.reason,i.note
              FROM supplier_invoice i JOIN supplier s ON s.business_id=i.business_id AND s.id=i.supplier_id
              LEFT JOIN supplier_invoice_balance o ON o.business_id=i.business_id AND o.invoice_id=i.id
              LEFT JOIN supplier_invoice_reversal v ON v.business_id=i.business_id AND v.invoice_id=i.id
              WHERE i.business_id=?1 ORDER BY i.rowid",
    },
    Sheet {
        name: "Supplier payments",
        about: "Money to suppliers, and money back with a minus.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("Supplier", Text, 28), ("How", Text, 13), ("Reference", Text, 18), ("Amount", Money, 14),
            ("Reversed because", Text, 26), ("Recorded by", Text, 20), ("Note", Text, 28),
        ],
        sql: "SELECT p.doc_number,p.business_date,s.name,replace(p.method,'_',' '),p.reference,CASE p.direction WHEN 'out' THEN p.amount_minor ELSE -p.amount_minor END,
                     v.reason,u.display_name,p.note
              FROM supplier_payment p JOIN supplier s ON s.business_id=p.business_id AND s.id=p.supplier_id
              LEFT JOIN supplier_payment_reversal v ON v.business_id=p.business_id AND v.payment_id=p.id
              LEFT JOIN app_user u ON u.business_id=p.business_id AND u.id=p.created_by
              WHERE p.business_id=?1 ORDER BY p.rowid",
    },
    Sheet {
        name: "Supplier credits",
        about: "What suppliers owe back, for returned goods or a correction.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("Supplier", Text, 28), ("Goods returned", Text, 18), ("Amount", Money, 14), ("Not used yet", Money, 14), ("Reason", Text, 30),
        ],
        sql: "SELECT k.doc_number,k.business_date,s.name,t.doc_number,k.amount_minor,a.available_minor,k.reason
              FROM supplier_credit k JOIN supplier s ON s.business_id=k.business_id AND s.id=k.supplier_id
              JOIN supplier_credit_balance a ON a.business_id=k.business_id AND a.credit_id=k.id
              LEFT JOIN supplier_return t ON t.business_id=k.business_id AND t.id=k.supplier_return_id
              WHERE k.business_id=?1 ORDER BY k.rowid",
    },
    Sheet {
        name: "Accounts",
        about: "What is in each cash, bank and mobile money account now.",
        columns: &[("Branch", Text, 18), ("Account", Text, 22), ("Kind", Text, 14), ("Balance", Money, 16), ("Active", Text, 8)],
        sql: "SELECT b.name,a.name,replace(a.kind,'_',' '),m.balance_minor,CASE WHEN a.is_active THEN 'yes' ELSE 'no' END
              FROM money_account a JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
              JOIN money_account_balance m ON m.business_id=a.business_id AND m.account_id=a.id
              WHERE a.business_id=?1 ORDER BY b.name,a.kind,a.name",
    },
    Sheet {
        name: "Expenses and money",
        about: "Expenses, opening balances, money moved between accounts, and the owner's money.",
        columns: &[
            ("Number", Text, 18), ("Date", When, 12), ("What", Text, 14), ("Category", Text, 20), ("Account", Text, 20), ("To account", Text, 20),
            ("Paid to", Text, 24), ("Amount", Money, 14), ("State", Text, 11), ("Recorded by", Text, 20), ("Note", Text, 28),
        ],
        sql: "SELECT d.doc_number,d.business_date,CASE d.doc_type WHEN 'contribution' THEN 'owner put in' WHEN 'drawing' THEN 'owner took out' ELSE d.doc_type END,
                     g.name,a.name,t.name,d.payee,d.amount_minor,d.status,u.display_name,d.note
              FROM cash_document d JOIN money_account a ON a.business_id=d.business_id AND a.id=d.account_id
              LEFT JOIN money_account t ON t.business_id=d.business_id AND t.id=d.to_account_id
              LEFT JOIN expense_category g ON g.business_id=d.business_id AND g.id=d.category_id
              LEFT JOIN app_user u ON u.business_id=d.business_id AND u.id=d.created_by
              WHERE d.business_id=?1 ORDER BY d.rowid",
    },
    Sheet {
        name: "Money movements",
        about: "Every amount that went into or out of an account.",
        columns: &[("When", When, 17), ("Branch", Text, 18), ("Account", Text, 22), ("What", Text, 18), ("Amount", Money, 16), ("Recorded by", Text, 20)],
        sql: "SELECT datetime(e.occurred_at,'localtime'),b.name,a.name,replace(e.entry_type,'_',' '),e.amount_minor,u.display_name
              FROM cash_entry e JOIN money_account a ON a.business_id=e.business_id AND a.id=e.account_id
              JOIN branch b ON b.business_id=e.business_id AND b.id=e.branch_id
              LEFT JOIN app_user u ON u.business_id=e.business_id AND u.id=e.actor_user_id
              WHERE e.business_id=?1 ORDER BY e.rowid",
    },
    Sheet {
        name: "Stock movements",
        about: "Every change of stock.",
        columns: &[
            ("When", When, 17), ("Location", Text, 20), ("Code", Text, 14), ("Product", Text, 34), ("What", Text, 16), ("Change", Quantity, 12),
            ("Unit", Text, 10), ("Recorded by", Text, 20),
        ],
        sql: "SELECT datetime(m.occurred_at,'localtime'),l.name,p.sku,p.name,replace(m.movement_type,'_',' '),m.qty_base,p.qty_scale,u.symbol,a.display_name
              FROM stock_movement m JOIN location l ON l.business_id=m.business_id AND l.id=m.location_id
              JOIN product p ON p.business_id=m.business_id AND p.id=m.product_id JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
              LEFT JOIN app_user a ON a.business_id=m.business_id AND a.id=m.actor_user_id
              WHERE m.business_id=?1 ORDER BY m.rowid",
    },
    Sheet {
        name: "Staff",
        about: "Employees and whether they can sign in.",
        columns: &[
            ("Number", Text, 12), ("Name", Text, 28), ("Job", Text, 20), ("Phone", Text, 16), ("Email", Text, 26), ("Branch", Text, 18), ("State", Text, 10), ("Signs in as", Text, 18),
        ],
        sql: "SELECT e.employee_number,e.full_name,e.job_title,e.phone,e.email,b.name,e.status,u.login
              FROM employee e LEFT JOIN branch b ON b.business_id=e.business_id AND b.id=e.home_branch_id
              LEFT JOIN app_user u ON u.business_id=e.business_id AND u.id=e.linked_user_id
              WHERE e.business_id=?1 ORDER BY lower(e.full_name)",
    },
    Sheet {
        name: "Branches",
        about: "Branches and their locations.",
        columns: &[("Code", Text, 10), ("Branch", Text, 24), ("Location", Text, 24), ("Kind", Text, 14), ("Address", Text, 30), ("Active", Text, 8)],
        sql: "SELECT b.code,b.name,l.name,l.kind,l.address,CASE WHEN b.is_active AND COALESCE(l.is_active,1) THEN 'yes' ELSE 'no' END
              FROM branch b LEFT JOIN location l ON l.business_id=b.business_id AND l.branch_id=b.id
              WHERE b.business_id=?1 ORDER BY b.name,l.name",
    },
    Sheet {
        name: "History",
        about: "Who did what and when.",
        columns: &[("When", When, 17), ("Who", Text, 24), ("What", Text, 30), ("Branch", Text, 18), ("Reason", Text, 40)],
        sql: "SELECT datetime(a.occurred_at,'localtime'),COALESCE(u.display_name,'The program'),replace(replace(a.action,'.',' '),'_',' '),b.name,a.reason
              FROM audit_log a LEFT JOIN app_user u ON u.business_id=a.business_id AND u.id=a.actor_user_id
              LEFT JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
              WHERE a.business_id=?1 ORDER BY a.rowid",
    },
];

/// Writes the workbook to a file that does not exist yet. Only for the owner.
/// `db` may be a second connection, so daily work goes on meanwhile.
pub fn write_records(db: &Database, actor: &Actor, path: &Path) -> Result<Written> {
    let (name, today, currency) = context::read(db, actor, |session| {
        if !session.is_owner {
            return Err(OpsError::denied("owner"));
        }
        let name: String = session.connection().query_row(
            "SELECT name FROM business WHERE id=?1",
            [&session.business_id],
            |row| row.get(0),
        )?;
        Ok((name, session.today.clone(), session.currency.clone()))
    })?;
    let looks = Looks::new();
    let mut book = Workbook::new();
    book.set_properties(&write::about_file(&format!("Records of {name}")));
    // Large sheets are kept on disk while they are written, beside the result.
    if let Some(folder) = path.parent() {
        excel(book.set_tempdir(folder))?;
    }

    let mut written = Written { sheets: 0, rows: 0 };
    let mut contents: Vec<(String, &str, u32)> = Vec::new();
    let about_first = excel(book.add_worksheet().set_name("About"));
    about_first?;
    for sheet in &SHEETS {
        for (part, rows) in write_sheet(db, &actor.business_id, &mut book, &looks, sheet)?
            .into_iter()
            .enumerate()
        {
            contents.push((part_name(sheet.name, part), sheet.about, rows));
            written.sheets += 1;
            written.rows += rows as usize;
        }
    }

    let sheet = excel(book.worksheet_from_index(0))?;
    excel(sheet.write_string_with_format(0, 0, format!("Records of {name}"), &looks.title))?;
    excel(sheet.write_string(
        1,
        0,
        format!("Made on {today}. All amounts are in {currency}."),
    ))?;
    excel(sheet.write_string_with_format(
        2,
        0,
        "This file is not locked. Anyone who has it can read it, so keep it in a safe place.",
        &looks.bold,
    ))?;
    write::heading(sheet, &looks, 4, &["Sheet", "What is on it", "Rows"])?;
    for (index, (name, about, rows)) in contents.iter().enumerate() {
        let row = 5 + index as u32;
        excel(sheet.write_string(row, 0, name))?;
        excel(sheet.write_string(row, 1, *about))?;
        write::quantity(sheet, &looks, row, 2, i64::from(*rows), 0)?;
    }
    for (column, width) in [(0, 24.0), (1, 84.0), (2, 12.0)] {
        excel(sheet.set_column_width(column, width))?;
    }
    excel(book.save(path))?;
    Ok(written)
}

fn part_name(name: &str, part: usize) -> String {
    if part == 0 {
        name.to_owned()
    } else {
        format!("{name} {}", part + 1)
    }
}

/// Writes one subject, on more than one sheet if Excel needs that, and answers
/// how many rows each got.
fn write_sheet(
    db: &Database,
    business_id: &str,
    book: &mut Workbook,
    looks: &Looks,
    about: &Sheet,
) -> Result<Vec<u32>> {
    let names: Vec<&str> = about.columns.iter().map(|c| c.0).collect();
    db.read(|connection| {
        Ok((|| -> Result<Vec<u32>> {
            let mut statement = connection.prepare(about.sql)?;
            let mut rows = statement.query([business_id])?;
            let mut counts = Vec::new();
            let mut next = rows.next()?;
            loop {
                let sheet = excel(book.add_worksheet_with_constant_memory())?;
                excel(sheet.set_name(part_name(about.name, counts.len())))?;
                for (column, (_, _, width)) in about.columns.iter().enumerate() {
                    excel(sheet.set_column_width(column as u16, f64::from(*width)))?;
                }
                excel(sheet.set_freeze_panes(1, 0))?;
                write::heading(sheet, looks, 0, &names)?;
                let mut count = 0;
                while let Some(row) = next {
                    count += 1;
                    let mut field = 0;
                    for (column, (_, is, _)) in about.columns.iter().enumerate() {
                        let column = column as u16;
                        let value = row.get_ref(field)?;
                        field += 1;
                        let scale = if *is == Quantity {
                            field += 1;
                            row.get::<_, u32>(field - 1)?
                        } else {
                            0
                        };
                        match (value, is) {
                            (ValueRef::Null, _) => {}
                            (ValueRef::Integer(minor), Money) => {
                                write::money(sheet, looks, count, column, minor)?;
                            }
                            (ValueRef::Integer(value), _) => {
                                write::quantity(sheet, looks, count, column, value, scale)?;
                            }
                            (ValueRef::Text(text), Number) => {
                                let text = String::from_utf8_lossy(text);
                                match text.replace(',', "").parse::<f64>() {
                                    Ok(value) => excel(sheet.write_number(count, column, value)),
                                    Err(_) => excel(sheet.write_string(count, column, text)),
                                }?;
                            }
                            (ValueRef::Text(text), When) => {
                                let text = String::from_utf8_lossy(text);
                                write::when(sheet, looks, count, column, &text)?;
                            }
                            (ValueRef::Text(text), _) => {
                                let text = String::from_utf8_lossy(text);
                                if !text.is_empty() {
                                    // Excel holds at most 32,767 signs in a cell.
                                    let text: String = text.chars().take(32_000).collect();
                                    excel(sheet.write_string(count, column, text))?;
                                }
                            }
                            (ValueRef::Real(_) | ValueRef::Blob(_), _) => {
                                return Err(failed("exporting", "unexpected value"));
                            }
                        }
                    }
                    next = rows.next()?;
                    if count == ROWS_PER_SHEET {
                        break;
                    }
                }
                if count > 0 {
                    excel(sheet.autofilter(0, 0, count, names.len() as u16 - 1))?;
                }
                counts.push(count);
                if next.is_none() {
                    return Ok(counts);
                }
            }
        })())
    })?
}
