//! Management reports, all in one shape: columns, rows, totals and notes.
//!
//! Every figure is worked out from posted records when asked for. A report
//! covers only the branches where the user holds every permission it needs, and
//! says which. Calculation rules are in docs/architecture/REPORT_DEFINITIONS.md.

use std::collections::BTreeMap;

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{currency_exponent, format_money, format_scaled};
use crate::context::{self, Session};
use crate::costing::{self, Costs};
use crate::{OpsError, Result};

#[path = "report_words.rs"]
mod words;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    SalesByProduct,
    SalesByCategory,
    SalesByCustomer,
    SalesBySeller,
    SalesByBranch,
    SalesByDay,
    SalesByMonth,
    PurchasesBySupplier,
    PurchasesByProduct,
    StockOnHand,
    StockMovements,
    CustomerBalances,
    SupplierBalances,
    Expenses,
    Cash,
    Profit,
    StaffActivity,
}

pub const ALL_REPORTS: [ReportKind; 17] = [
    ReportKind::SalesByProduct,
    ReportKind::SalesByCategory,
    ReportKind::SalesByCustomer,
    ReportKind::SalesBySeller,
    ReportKind::SalesByBranch,
    ReportKind::SalesByDay,
    ReportKind::SalesByMonth,
    ReportKind::PurchasesBySupplier,
    ReportKind::PurchasesByProduct,
    ReportKind::StockOnHand,
    ReportKind::StockMovements,
    ReportKind::CustomerBalances,
    ReportKind::SupplierBalances,
    ReportKind::Expenses,
    ReportKind::Cash,
    ReportKind::Profit,
    ReportKind::StaffActivity,
];

impl ReportKind {
    fn permissions(self) -> &'static [&'static str] {
        match self {
            Self::SalesByProduct
            | Self::SalesByCategory
            | Self::SalesBySeller
            | Self::SalesByBranch
            | Self::SalesByDay
            | Self::SalesByMonth => &["sale.view"],
            Self::SalesByCustomer => &["sale.view", "customer.view"],
            Self::PurchasesBySupplier | Self::PurchasesByProduct => &["supplier.view", "cost.view"],
            Self::StockOnHand | Self::StockMovements => &["stock.view"],
            Self::CustomerBalances => &["customer.view"],
            Self::SupplierBalances => &["supplier.view"],
            Self::Expenses => &["expense.view"],
            Self::Cash => &["cash.view"],
            Self::Profit => &["sale.view", "cost.view", "expense.view"],
            Self::StaffActivity => &["audit.view"],
        }
    }

    /// Reports of how things stand now, which take no period.
    pub fn is_as_at_now(self) -> bool {
        matches!(
            self,
            Self::StockOnHand | Self::CustomerBalances | Self::SupplierBalances
        )
    }

    fn name(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(name)) => name,
            _ => "report".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportRequest {
    pub kind: ReportKind,
    /// Required except for reports of how things stand now.
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    /// One branch instead of every permitted one.
    pub branch_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnType {
    Text,
    Money,
    Quantity,
    Count,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    /// Stable name; `label` is what people read.
    pub key: &'static str,
    pub label: &'static str,
    #[serde(rename = "type")]
    pub kind: ColumnType,
}

/// A typed value; screens receive it already formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    Money(i64),
    Quantity(i64, u32),
    Count(i64),
    /// Not known, for example the cost of goods recorded without one.
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// `product`, `customer`, `supplier`, `branch`, `account` or `user`.
    pub kind: &'static str,
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRow {
    /// The record to open for the detail behind the row.
    pub link: Option<Link>,
    pub cells: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub kind: ReportKind,
    pub title: &'static str,
    /// `None` for reports of how things stand now.
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    /// Names of the branches included.
    pub branches: Vec<String>,
    pub currency: String,
    /// UTC.
    pub generated_at: String,
    pub generated_by: String,
    pub columns: Vec<Column>,
    pub rows: Vec<ReportRow>,
    /// One per column; `None` where adding up means nothing or is not known.
    pub totals: Vec<Option<String>>,
    /// Things the reader must know. Sent as sentences; the codes are `cost_moving_average` or `cost_fifo`,
    /// `cost_incomplete`, `cash_is_not_sales`, `not_full_accounts`,
    /// `excludes_goods_on_the_way`, `accounts_no_due_date_as_not_due`.
    #[serde(serialize_with = "sentences")]
    pub notes: Vec<&'static str>,
}

fn sentences<S: serde::Serializer>(
    notes: &[&'static str],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_seq(notes.iter().map(|code| words::note(code)))
}

struct Table {
    columns: Vec<Column>,
    rows: Vec<(Option<Link>, Vec<Cell>)>,
    totals: Vec<Cell>,
    notes: Vec<&'static str>,
}

/// Branches in the report, and the period.
struct Range {
    all: bool,
    branches: String,
    from: String,
    to: String,
}

fn text(key: &'static str) -> Column {
    Column {
        key,
        label: words::heading(key),
        kind: ColumnType::Text,
    }
}
fn money(key: &'static str) -> Column {
    Column {
        key,
        label: words::heading(key),
        kind: ColumnType::Money,
    }
}
fn quantity(key: &'static str) -> Column {
    Column {
        key,
        label: words::heading(key),
        kind: ColumnType::Quantity,
    }
}
fn count(key: &'static str) -> Column {
    Column {
        key,
        label: words::heading(key),
        kind: ColumnType::Count,
    }
}

fn link(kind: &'static str, id: Option<String>) -> Option<Link> {
    id.map(|id| Link { kind, id })
}

/// Adds up money and count columns. An unknown value makes the total unknown.
fn totals(columns: &[Column], rows: &[(Option<Link>, Vec<Cell>)]) -> Vec<Cell> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let mut sum = 0_i64;
            for (_, cells) in rows {
                match (&column.kind, &cells[index]) {
                    (ColumnType::Money, Cell::Money(v)) | (ColumnType::Count, Cell::Count(v)) => {
                        sum += v
                    }
                    _ => return Cell::Unknown,
                }
            }
            match column.kind {
                ColumnType::Money => Cell::Money(sum),
                ColumnType::Count => Cell::Count(sum),
                _ => Cell::Unknown,
            }
        })
        .collect()
}

fn table(
    columns: Vec<Column>,
    rows: Vec<(Option<Link>, Vec<Cell>)>,
    notes: Vec<&'static str>,
) -> Table {
    let totals = totals(&columns, &rows);
    Table {
        columns,
        rows,
        totals,
        notes,
    }
}

// Sales ------------------------------------------------------------------------------

/// One row per sold or returned line. Returned amounts and quantities are apart.
const SALES_LINES: &str = "
  SELECT s.business_date AS day,s.branch_id,s.customer_id,s.customer_name,s.created_by,l.product_id,
         l.qty_base AS sold_qty,l.line_total_minor AS sold,0 AS back_qty,0 AS back,s.id AS sale_id
    FROM sale s JOIN sale_line l ON l.business_id=s.business_id AND l.sale_id=s.id
    WHERE s.business_id=?1 AND s.status='posted'
  UNION ALL
  SELECT r.business_date,r.branch_id,s.customer_id,s.customer_name,s.created_by,l.product_id,0,0,x.qty_base,x.value_minor,NULL
    FROM sale_return r JOIN sale_return_line x ON x.business_id=r.business_id AND x.return_id=r.id
    JOIN sale_line l ON l.business_id=x.business_id AND l.id=x.sale_line_id
    JOIN sale s ON s.business_id=r.business_id AND s.id=r.sale_id
    WHERE r.business_id=?1";

fn sales(session: &Session<'_>, range: &Range, kind: ReportKind) -> Result<Table> {
    // (link kind, id, label, extra joins)
    let (what, id, label, join) = match kind {
        ReportKind::SalesByCategory => (
            "",
            "NULL",
            "COALESCE(c.name,'')",
            "JOIN product p ON p.business_id=?1 AND p.id=t.product_id LEFT JOIN category c ON c.business_id=?1 AND c.id=p.category_id",
        ),
        ReportKind::SalesByCustomer => (
            "customer",
            "t.customer_id",
            "COALESCE(c.name,'')",
            "LEFT JOIN customer c ON c.business_id=?1 AND c.id=t.customer_id",
        ),
        ReportKind::SalesBySeller => (
            "user",
            "t.created_by",
            "COALESCE(u.display_name,'')",
            "LEFT JOIN app_user u ON u.business_id=?1 AND u.id=t.created_by",
        ),
        ReportKind::SalesByBranch => (
            "branch",
            "t.branch_id",
            "b.name",
            "JOIN branch b ON b.business_id=?1 AND b.id=t.branch_id",
        ),
        ReportKind::SalesByDay => ("", "NULL", "t.day", ""),
        ReportKind::SalesByMonth => ("", "NULL", "substr(t.day,1,7)", ""),
        _ => return sales_by_product(session, range),
    };
    let order = if matches!(kind, ReportKind::SalesByDay | ReportKind::SalesByMonth) {
        "2"
    } else {
        "sum(t.sold)-sum(t.back) DESC,2"
    };
    let mut statement = session.connection().prepare(&format!(
        "SELECT {id},{label},count(DISTINCT t.sale_id),sum(t.sold),sum(t.back) FROM ({SALES_LINES}) t {join}
         WHERE (?2 OR t.branch_id IN (SELECT value FROM json_each(?3))) AND t.day BETWEEN ?4 AND ?5
         GROUP BY 1,2 ORDER BY {order}"
    ))?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                let (sold, back): (i64, i64) = (row.get(3)?, row.get(4)?);
                Ok((
                    link(what, row.get(0)?).filter(|l| !l.kind.is_empty()),
                    vec![
                        Cell::Text(row.get(1)?),
                        Cell::Count(row.get(2)?),
                        Cell::Money(sold),
                        Cell::Money(back),
                        Cell::Money(sold - back),
                    ],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut done = table(
        vec![
            text("name"),
            count("sales"),
            money("sold"),
            money("returned"),
            money("net"),
        ],
        rows,
        vec!["cash_is_not_sales"],
    );
    if kind == ReportKind::SalesByCategory {
        // One sale can hold several categories, so these counts overlap.
        done.totals[1] = Cell::Unknown;
    }
    Ok(done)
}

fn sales_by_product(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(&format!(
        "SELECT p.id,p.sku,p.name,u.symbol,p.qty_scale,sum(t.sold_qty),sum(t.back_qty),sum(t.sold),sum(t.back)
         FROM ({SALES_LINES}) t JOIN product p ON p.business_id=?1 AND p.id=t.product_id
         JOIN unit u ON u.business_id=?1 AND u.id=p.base_unit_id
         WHERE (?2 OR t.branch_id IN (SELECT value FROM json_each(?3))) AND t.day BETWEEN ?4 AND ?5
         GROUP BY p.id ORDER BY sum(t.sold)-sum(t.back) DESC,lower(p.name)"
    ))?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                let scale: u32 = row.get(4)?;
                let (sold, back): (i64, i64) = (row.get(7)?, row.get(8)?);
                Ok((
                    link("product", row.get(0)?),
                    vec![
                        Cell::Text(row.get(1)?),
                        Cell::Text(row.get(2)?),
                        Cell::Text(row.get(3)?),
                        Cell::Quantity(row.get(5)?, scale),
                        Cell::Quantity(row.get(6)?, scale),
                        Cell::Money(sold),
                        Cell::Money(back),
                        Cell::Money(sold - back),
                    ],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![
            text("sku"),
            text("product"),
            text("unit"),
            quantity("soldQuantity"),
            quantity("returnedQuantity"),
            money("sold"),
            money("returned"),
            money("net"),
        ],
        rows,
        vec!["cash_is_not_sales"],
    ))
}

// Purchases ---------------------------------------------------------------------------

fn purchases_by_supplier(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT s.id,s.name,sum(e.orders),sum(e.deliveries),sum(e.invoiced),sum(e.credited),sum(e.paid) FROM (
           SELECT supplier_id,branch_id,business_date AS day,1 AS orders,0 AS deliveries,0 AS invoiced,0 AS credited,0 AS paid
             FROM purchase_order WHERE business_id=?1 AND status IN ('approved','closed')
           UNION ALL
           SELECT r.supplier_id,r.branch_id,r.business_date,0,1,0,0,0 FROM goods_receipt r WHERE r.business_id=?1
             AND NOT EXISTS(SELECT 1 FROM goods_receipt_reversal v WHERE v.business_id=r.business_id AND v.receipt_id=r.id)
           UNION ALL
           SELECT supplier_id,branch_id,business_date,0,0,total_minor,0,0 FROM supplier_invoice WHERE business_id=?1 AND is_opening=0
           UNION ALL
           SELECT i.supplier_id,i.branch_id,v.business_date,0,0,-i.total_minor,0,0
             FROM supplier_invoice_reversal v JOIN supplier_invoice i ON i.business_id=v.business_id AND i.id=v.invoice_id
             WHERE v.business_id=?1 AND i.is_opening=0
           UNION ALL
           SELECT supplier_id,branch_id,business_date,0,0,0,amount_minor,0 FROM supplier_credit WHERE business_id=?1
           UNION ALL
           SELECT supplier_id,branch_id,business_date,0,0,0,0,CASE direction WHEN 'out' THEN amount_minor ELSE -amount_minor END
             FROM supplier_payment WHERE business_id=?1
           UNION ALL
           SELECT p.supplier_id,p.branch_id,v.business_date,0,0,0,0,-p.amount_minor
             FROM supplier_payment_reversal v JOIN supplier_payment p ON p.business_id=v.business_id AND p.id=v.payment_id WHERE v.business_id=?1
         ) e JOIN supplier s ON s.business_id=?1 AND s.id=e.supplier_id
         WHERE (?2 OR e.branch_id IN (SELECT value FROM json_each(?3))) AND e.day BETWEEN ?4 AND ?5
         GROUP BY s.id ORDER BY sum(e.invoiced)-sum(e.credited) DESC,lower(s.name)",
    )?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                let (invoiced, credited): (i64, i64) = (row.get(4)?, row.get(5)?);
                Ok((
                    link("supplier", row.get(0)?),
                    vec![
                        Cell::Text(row.get(1)?),
                        Cell::Count(row.get(2)?),
                        Cell::Count(row.get(3)?),
                        Cell::Money(invoiced),
                        Cell::Money(credited),
                        Cell::Money(invoiced - credited),
                        Cell::Money(row.get(6)?),
                    ],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![
            text("supplier"),
            count("orders"),
            count("deliveries"),
            money("invoiced"),
            money("credited"),
            money("net"),
            money("paid"),
        ],
        rows,
        vec![],
    ))
}

fn purchases_by_product(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT p.id,p.sku,p.name,u.symbol,p.qty_scale,n.qty_base,n.damaged_base,n.unit_cost_minor,n.factor_num,n.factor_den,
                COALESCE((SELECT sum(x.qty_base) FROM supplier_invoice_line x WHERE x.business_id=n.business_id AND x.receipt_line_id=n.id
                   AND NOT EXISTS(SELECT 1 FROM supplier_invoice_reversal v WHERE v.business_id=x.business_id AND v.invoice_id=x.invoice_id)),0),
                COALESCE((SELECT sum(x.amount_minor) FROM supplier_invoice_line x WHERE x.business_id=n.business_id AND x.receipt_line_id=n.id
                   AND NOT EXISTS(SELECT 1 FROM supplier_invoice_reversal v WHERE v.business_id=x.business_id AND v.invoice_id=x.invoice_id)),0)
         FROM goods_receipt r JOIN goods_receipt_line n ON n.business_id=r.business_id AND n.receipt_id=r.id
         JOIN product p ON p.business_id=n.business_id AND p.id=n.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE r.business_id=?1 AND (?2 OR r.branch_id IN (SELECT value FROM json_each(?3))) AND r.business_date BETWEEN ?4 AND ?5
           AND NOT EXISTS(SELECT 1 FROM goods_receipt_reversal v WHERE v.business_id=r.business_id AND v.receipt_id=r.id)
         ORDER BY lower(p.name),p.id",
    )?;
    struct Sum {
        labels: [String; 3],
        scale: u32,
        accepted: i64,
        damaged: i64,
        expected: Option<i64>,
        invoiced: i64,
        difference: Option<i64>,
    }
    let mut sums: Vec<(String, Sum)> = Vec::new();
    let mut rows = statement.query(params![
        session.business_id,
        range.all,
        range.branches,
        range.from,
        range.to
    ])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let scale: u32 = row.get(4)?;
        let (accepted, damaged): (i64, i64) = (row.get(5)?, row.get(6)?);
        let cost: Option<i64> = row.get(7)?;
        let factor: (i64, i64) = (row.get(8)?, row.get(9)?);
        let (invoiced_qty, invoiced): (i64, i64) = (row.get(10)?, row.get(11)?);
        let at_cost = |quantity| {
            cost.map(|c| crate::amounts::line_amount(c, quantity, factor.0, factor.1, scale))
                .transpose()
        };
        // Charged more or less than the delivery's recorded cost.
        let difference = at_cost(invoiced_qty)?.map(|expected| invoiced - expected);
        let expected = at_cost(accepted)?;
        if sums.last().is_none_or(|s| s.0 != id) {
            sums.push((
                id,
                Sum {
                    labels: [row.get(1)?, row.get(2)?, row.get(3)?],
                    scale,
                    accepted: 0,
                    damaged: 0,
                    expected: Some(0),
                    invoiced: 0,
                    difference: Some(0),
                },
            ));
        }
        let sum = &mut sums.last_mut().expect("just added").1;
        sum.accepted += accepted;
        sum.damaged += damaged;
        sum.invoiced += invoiced;
        sum.expected = sum.expected.zip(expected).map(|(a, b)| a + b);
        sum.difference = sum.difference.zip(difference).map(|(a, b)| a + b);
    }
    let known = |value: Option<i64>| value.map_or(Cell::Unknown, Cell::Money);
    let mut notes = vec![];
    if sums.iter().any(|s| s.1.expected.is_none()) {
        notes.push("cost_incomplete");
    }
    let rows = sums
        .into_iter()
        .map(|(id, s)| {
            let [sku, name, unit] = s.labels;
            (
                link("product", Some(id)),
                vec![
                    Cell::Text(sku),
                    Cell::Text(name),
                    Cell::Text(unit),
                    Cell::Quantity(s.accepted, s.scale),
                    Cell::Quantity(s.damaged, s.scale),
                    known(s.expected),
                    Cell::Money(s.invoiced),
                    known(s.difference),
                ],
            )
        })
        .collect();
    Ok(table(
        vec![
            text("sku"),
            text("product"),
            text("unit"),
            quantity("accepted"),
            quantity("damaged"),
            money("deliveredCost"),
            money("invoiced"),
            money("priceDifference"),
        ],
        rows,
        notes,
    ))
}

// Stock ----------------------------------------------------------------------------------

fn stock_on_hand(session: &Session<'_>, range: &Range, sees_cost: bool) -> Result<Table> {
    let costs = if sees_cost {
        costing::replay(session.connection(), &session.business_id)?
    } else {
        Costs::hidden()
    };
    let mut statement = session.connection().prepare(
        "SELECT p.id,p.sku,p.name,l.name,b.name,u.symbol,p.qty_scale,k.on_hand_base FROM stock_balance k
         JOIN location l ON l.business_id=k.business_id AND l.id=k.location_id
         JOIN branch b ON b.business_id=l.business_id AND b.id=l.branch_id
         JOIN product p ON p.business_id=k.business_id AND p.id=k.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE k.business_id=?1 AND (?2 OR l.branch_id IN (SELECT value FROM json_each(?3))) AND k.on_hand_base<>0
         ORDER BY lower(p.name),p.id,lower(l.name)",
    )?;
    let mut found = statement.query(params![session.business_id, range.all, range.branches])?;
    let mut rows = Vec::new();
    let mut incomplete = false;
    while let Some(row) = found.next()? {
        let id: String = row.get(0)?;
        let on_hand: i64 = row.get(7)?;
        let mut cells = vec![
            Cell::Text(row.get(1)?),
            Cell::Text(row.get(2)?),
            Cell::Text(row.get(3)?),
            Cell::Text(row.get(4)?),
            Cell::Text(row.get(5)?),
            Cell::Quantity(on_hand, row.get(6)?),
        ];
        if sees_cost {
            let value = costs.value_of(&id, on_hand)?;
            incomplete |= value.is_none();
            cells.push(value.map_or(Cell::Unknown, Cell::Money));
        }
        rows.push((link("product", Some(id)), cells));
    }
    let mut columns = vec![
        text("sku"),
        text("product"),
        text("location"),
        text("branch"),
        text("unit"),
        quantity("onHand"),
    ];
    let mut notes = vec!["excludes_goods_on_the_way"];
    if sees_cost {
        columns.push(money("estimatedValue"));
        notes.push(costs.method.note());
    }
    if incomplete {
        notes.push("cost_incomplete");
    }
    Ok(table(columns, rows, notes))
}

fn stock_movements(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT p.id,p.sku,p.name,u.symbol,p.qty_scale,
                sum(CASE WHEN m.business_date<?4 THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind IN ('opening','receipt') THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind='sale' THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind='sale_return' THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind='supplier_return' THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind IN ('transfer_in','transfer_out') THEN m.qty_base ELSE 0 END),
                sum(CASE WHEN m.business_date>=?4 AND m.kind='adjustment' THEN m.qty_base ELSE 0 END),
                sum(m.qty_base)
         FROM (SELECT x.*,COALESCE((SELECT o.movement_type FROM stock_movement o WHERE o.business_id=x.business_id AND o.id=x.reverses_id),
                                   x.movement_type) AS kind
               FROM stock_movement x WHERE x.business_id=?1 AND x.business_date<=?5) m
         JOIN product p ON p.business_id=m.business_id AND p.id=m.product_id
         JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
         WHERE ?2 OR m.branch_id IN (SELECT value FROM json_each(?3))
         GROUP BY p.id ORDER BY lower(p.name),p.id",
    )?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                let scale: u32 = row.get(4)?;
                let mut cells = vec![
                    Cell::Text(row.get(1)?),
                    Cell::Text(row.get(2)?),
                    Cell::Text(row.get(3)?),
                ];
                for index in 5..13 {
                    cells.push(Cell::Quantity(row.get(index)?, scale));
                }
                Ok((link("product", row.get(0)?), cells))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![
            text("sku"),
            text("product"),
            text("unit"),
            quantity("opening"),
            quantity("receivedIn"),
            quantity("soldOut"),
            quantity("customerReturns"),
            quantity("supplierReturns"),
            quantity("transfers"),
            quantity("adjustments"),
            quantity("closing"),
        ],
        rows,
        vec![],
    ))
}

// Who owes what ----------------------------------------------------------------------------

/// Four age columns by the number of days given to `?4`-relative dates.
fn balances(
    session: &Session<'_>,
    range: &Range,
    sql: &str,
    what: &'static str,
    columns: Vec<Column>,
    notes: Vec<&'static str>,
) -> Result<Table> {
    let mut statement = session.connection().prepare(sql)?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                session.today
            ],
            |row| {
                let mut cells = vec![Cell::Text(row.get(1)?), Cell::Text(row.get(2)?)];
                let mut owed = 0;
                for index in 3..7 {
                    let part: i64 = row.get(index)?;
                    owed += part;
                    cells.push(Cell::Money(part));
                }
                let credit: i64 = row.get(7)?;
                cells.push(Cell::Money(owed));
                cells.push(Cell::Money(credit));
                cells.push(Cell::Money(owed - credit));
                Ok((link(what, row.get(0)?), cells))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(columns, rows, notes))
}

fn customer_balances(session: &Session<'_>, range: &Range) -> Result<Table> {
    balances(
        session,
        range,
        "SELECT c.id,c.name,c.phone,sum(e.a),sum(e.b),sum(e.c),sum(e.d),sum(e.credit) FROM (
           SELECT customer_id,outstanding_minor*(age<=30) AS a,outstanding_minor*(age BETWEEN 31 AND 60) AS b,
                  outstanding_minor*(age BETWEEN 61 AND 90) AS c,outstanding_minor*(age>90) AS d,0 AS credit
             FROM (SELECT b.customer_id,b.outstanding_minor,CAST(julianday(?4)-julianday(b.business_date) AS INTEGER) AS age
                   FROM customer_debt b
                   WHERE b.business_id=?1 AND b.outstanding_minor>0 AND b.customer_id IS NOT NULL
                     AND (?2 OR b.branch_id IN (SELECT value FROM json_each(?3))))
           UNION ALL
           SELECT customer_id,0,0,0,0,available_minor FROM customer_credit_balance WHERE business_id=?1 AND available_minor>0
             AND customer_id IS NOT NULL AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
         ) e JOIN customer c ON c.business_id=?1 AND c.id=e.customer_id
         GROUP BY c.id ORDER BY sum(e.a+e.b+e.c+e.d)-sum(e.credit) DESC,lower(c.name)",
        "customer",
        vec![
            text("customer"),
            text("phone"),
            money("days0to30"),
            money("days31to60"),
            money("days61to90"),
            money("daysOver90"),
            money("owed"),
            money("credit"),
            money("balance"),
        ],
        vec![],
    )
}

fn supplier_balances(session: &Session<'_>, range: &Range) -> Result<Table> {
    balances(
        session,
        range,
        "SELECT s.id,s.name,s.phone,sum(e.a),sum(e.b),sum(e.c),sum(e.d),sum(e.credit) FROM (
           SELECT supplier_id,outstanding_minor*(late<=0) AS a,outstanding_minor*(late BETWEEN 1 AND 30) AS b,
                  outstanding_minor*(late BETWEEN 31 AND 60) AS c,outstanding_minor*(late>60) AS d,0 AS credit
             FROM (SELECT b.supplier_id,b.outstanding_minor,
                          COALESCE(CAST(julianday(?4)-julianday(i.due_date) AS INTEGER),0) AS late
                   FROM supplier_invoice_balance b JOIN supplier_invoice i ON i.business_id=b.business_id AND i.id=b.invoice_id
                   WHERE b.business_id=?1 AND b.outstanding_minor>0 AND (?2 OR b.branch_id IN (SELECT value FROM json_each(?3))))
           UNION ALL
           SELECT supplier_id,0,0,0,0,available_minor FROM supplier_credit_balance WHERE business_id=?1 AND available_minor>0
             AND (?2 OR branch_id IN (SELECT value FROM json_each(?3)))
         ) e JOIN supplier s ON s.business_id=?1 AND s.id=e.supplier_id
         GROUP BY s.id ORDER BY sum(e.a+e.b+e.c+e.d)-sum(e.credit) DESC,lower(s.name)",
        "supplier",
        vec![
            text("supplier"),
            text("phone"),
            money("notDue"),
            money("late1to30"),
            money("late31to60"),
            money("lateOver60"),
            money("owed"),
            money("credit"),
            money("balance"),
        ],
        vec!["accounts_no_due_date_as_not_due"],
    )
}

// Money --------------------------------------------------------------------------------------

fn expenses(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT g.name,count(DISTINCT CASE WHEN d.status='posted' THEN d.id END),-sum(e.amount_minor)
         FROM cash_entry e
         JOIN cash_document d ON e.source_type='cash_document' AND d.business_id=e.business_id AND d.id=e.source_id AND d.doc_type='expense'
         JOIN expense_category g ON g.business_id=d.business_id AND g.id=d.category_id
         WHERE e.business_id=?1 AND (?2 OR e.branch_id IN (SELECT value FROM json_each(?3))) AND e.business_date BETWEEN ?4 AND ?5
         GROUP BY g.id ORDER BY sum(e.amount_minor),lower(g.name)",
    )?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                Ok((
                    None,
                    vec![
                        Cell::Text(row.get(0)?),
                        Cell::Count(row.get(1)?),
                        Cell::Money(row.get(2)?),
                    ],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![text("category"), count("expenses"), money("amount")],
        rows,
        vec![],
    ))
}

fn cash(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT a.id,a.name,b.name,a.kind,
                COALESCE(sum(CASE WHEN e.business_date<?4 THEN e.amount_minor END),0),
                COALESCE(sum(CASE WHEN e.business_date>=?4 AND e.amount_minor>0 THEN e.amount_minor END),0),
                COALESCE(sum(CASE WHEN e.business_date>=?4 AND e.amount_minor<0 THEN e.amount_minor END),0)
         FROM money_account a JOIN branch b ON b.business_id=a.business_id AND b.id=a.branch_id
         LEFT JOIN cash_entry e ON e.business_id=a.business_id AND e.account_id=a.id AND e.business_date<=?5
         WHERE a.business_id=?1 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3)))
         GROUP BY a.id HAVING ?6 IS NULL OR a.branch_id=?6 OR count(e.id)>0
         ORDER BY lower(b.name),a.kind<>'cash',lower(a.name)",
    )?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to,
                session.money_branch()
            ],
            |row| {
                let (opening, money_in, money_out): (i64, i64, i64) =
                    (row.get(4)?, row.get(5)?, row.get(6)?);
                Ok((
                    link("account", row.get(0)?),
                    vec![
                        Cell::Text(row.get(1)?),
                        Cell::Text(row.get(2)?),
                        Cell::Text(words::account_kind(&row.get::<_, String>(3)?).to_owned()),
                        Cell::Money(opening),
                        Cell::Money(money_in),
                        Cell::Money(-money_out),
                        Cell::Money(opening + money_in + money_out),
                    ],
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![
            text("account"),
            text("branch"),
            text("accountKind"),
            money("opening"),
            money("moneyIn"),
            money("moneyOut"),
            money("closing"),
        ],
        rows,
        vec!["cash_is_not_sales"],
    ))
}

/// Revenue less estimated cost and expenses. A figure that rests on an unknown
/// cost is left unknown instead of being understated.
fn profit(session: &Session<'_>, range: &Range) -> Result<Table> {
    let bounds = params![
        session.business_id,
        range.all,
        range.branches,
        range.from,
        range.to
    ];
    let (sold, returned): (i64, i64) = session.connection().query_row(
        &format!(
            "SELECT COALESCE(sum(sold),0),COALESCE(sum(back),0) FROM ({SALES_LINES})
             WHERE (?2 OR branch_id IN (SELECT value FROM json_each(?3))) AND day BETWEEN ?4 AND ?5"
        ),
        bounds,
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let expenses: i64 = session.connection().query_row(
        "SELECT COALESCE(-sum(e.amount_minor),0) FROM cash_entry e
         JOIN cash_document d ON e.source_type='cash_document' AND d.business_id=e.business_id AND d.id=e.source_id AND d.doc_type='expense'
         WHERE e.business_id=?1 AND (?2 OR e.branch_id IN (SELECT value FROM json_each(?3))) AND e.business_date BETWEEN ?4 AND ?5",
        bounds,
        |row| row.get(0),
    )?;
    let costs = costing::replay(session.connection(), &session.business_id)?;
    let allowed: Vec<String> = serde_json::from_str(&range.branches).expect("own list");
    let mut by_kind: BTreeMap<&str, Option<i64>> = [("adjustment", Some(0)), ("sale", Some(0))]
        .into_iter()
        .collect();
    for issue in &costs.issues {
        if issue.business_date < range.from
            || issue.business_date > range.to
            || !(range.all || allowed.contains(&issue.branch_id))
        {
            continue;
        }
        let group = match issue.kind {
            "sale" | "sale_return" => "sale",
            _ => "adjustment",
        };
        let sum = by_kind.entry(group).or_insert(Some(0));
        *sum = sum.zip(issue.cost).map(|(a, b)| a + b);
    }
    let (cost, losses) = (by_kind["sale"], by_kind["adjustment"]);
    let gross = cost.map(|c| sold - returned - c);
    let result = gross.zip(losses).map(|(g, l)| g - l - expenses);
    let known = |value: Option<i64>| value.map_or(Cell::Unknown, Cell::Money);
    let mut notes = vec![costs.method.note(), "not_full_accounts"];
    if result.is_none() {
        notes.push("cost_incomplete");
    }
    let rows = [
        ("Sales", Cell::Money(sold)),
        ("Returned by customers", Cell::Money(-returned)),
        ("Net sales", Cell::Money(sold - returned)),
        ("Cost of goods sold", known(cost.map(|c| -c))),
        ("Gross profit", known(gross)),
        ("Stock losses", known(losses.map(|l| -l))),
        ("Expenses", Cell::Money(-expenses)),
        ("Estimated profit", known(result)),
    ]
    .into_iter()
    .map(|(line, cell)| (None, vec![Cell::Text(line.to_owned()), cell]))
    .collect();
    Ok(Table {
        columns: vec![text("line"), money("amount")],
        rows,
        totals: vec![Cell::Unknown, Cell::Unknown],
        notes,
    })
}

// People ----------------------------------------------------------------------------------------

fn staff_activity(session: &Session<'_>, range: &Range) -> Result<Table> {
    let mut statement = session.connection().prepare(
        "SELECT a.actor_user_id,COALESCE(u.display_name,'Unknown'),count(*),sum(a.action='sale.posted'),
                sum(a.action IN ('payment.received','supplier_payment.recorded')),
                sum(a.action LIKE '%.reversed' OR a.action IN ('stock.document_reversed','return.posted','payment.refunded')),
                sum(a.action='access.denied')
         FROM audit_log a LEFT JOIN app_user u ON u.business_id=a.business_id AND u.id=a.actor_user_id
         WHERE a.business_id=?1 AND (?2 OR a.branch_id IN (SELECT value FROM json_each(?3)))
           AND date(a.occurred_at,'localtime') BETWEEN ?4 AND ?5
         GROUP BY a.actor_user_id ORDER BY count(*) DESC,lower(u.display_name)",
    )?;
    let rows = statement
        .query_map(
            params![
                session.business_id,
                range.all,
                range.branches,
                range.from,
                range.to
            ],
            |row| {
                let mut cells = vec![Cell::Text(row.get(1)?)];
                for index in 2..7 {
                    cells.push(Cell::Count(row.get(index)?));
                }
                Ok((link("user", row.get(0)?), cells))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(table(
        vec![
            text("person"),
            count("events"),
            count("salesCompleted"),
            count("paymentsRecorded"),
            count("reversalsAndReturns"),
            count("refusedAttempts"),
        ],
        rows,
        vec![],
    ))
}

// Running and saving a report ------------------------------------------------------------------------

fn build(session: &Session<'_>, request: &ReportRequest) -> Result<(Report, Table)> {
    let needs = request.kind.permissions();
    let (mut all, mut branches) = session.branches_with_all(needs);
    if !all && branches == "[]" {
        let missing = needs
            .iter()
            .find(|code| !session.allows(code, context::Scope::Any))
            .unwrap_or(&needs[0]);
        return Err(OpsError::denied(missing));
    }
    if let Some(branch) = request.branch_id.as_deref().filter(|b| !b.is_empty()) {
        for permission in needs {
            session.require(permission, context::Scope::Branch(branch))?;
        }
        all = false;
        branches = json!([branch]).to_string();
    }
    let names: Vec<String> = {
        let mut statement = session.connection().prepare(
            "SELECT name FROM branch WHERE business_id=?1 AND (?2 OR id IN (SELECT value FROM json_each(?3))) ORDER BY lower(name)",
        )?;
        let rows = statement.query_map(params![session.business_id, all, branches], |row| {
            row.get(0)
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    if names.is_empty() {
        return Err(OpsError::NotFound("branch"));
    }
    let (from, to) = if request.kind.is_as_at_now() {
        (String::new(), session.today.clone())
    } else {
        let from = request.date_from.as_deref().unwrap_or_default().trim();
        let to = request.date_to.as_deref().unwrap_or_default().trim();
        session.period(from, to)?;
        (from.to_owned(), to.to_owned())
    };
    let range = Range {
        all,
        branches,
        from,
        to,
    };
    let table = match request.kind {
        ReportKind::PurchasesBySupplier => purchases_by_supplier(session, &range)?,
        ReportKind::PurchasesByProduct => purchases_by_product(session, &range)?,
        ReportKind::StockOnHand => {
            let (cost_all, cost_branches) = session.branches_with(&["cost.view"]);
            let held: Vec<String> = serde_json::from_str(&cost_branches).expect("own list");
            let wanted: Vec<String> = serde_json::from_str(&range.branches).expect("own list");
            let sees_cost = cost_all || (!range.all && wanted.iter().all(|b| held.contains(b)));
            stock_on_hand(session, &range, sees_cost)?
        }
        ReportKind::StockMovements => stock_movements(session, &range)?,
        ReportKind::CustomerBalances => customer_balances(session, &range)?,
        ReportKind::SupplierBalances => supplier_balances(session, &range)?,
        ReportKind::Expenses => expenses(session, &range)?,
        ReportKind::Cash => cash(session, &range)?,
        ReportKind::Profit => profit(session, &range)?,
        ReportKind::StaffActivity => staff_activity(session, &range)?,
        sales_kind => sales(session, &range, sales_kind)?,
    };
    let show = |cell: &Cell| -> Result<Option<String>> {
        Ok(match cell {
            Cell::Text(value) => Some(value.clone()),
            Cell::Money(minor) => Some(format_money(*minor, &session.currency)?),
            Cell::Quantity(value, scale) => Some(format_scaled(*value, *scale)),
            Cell::Count(value) => Some(value.to_string()),
            Cell::Unknown => None,
        })
    };
    let now_only = request.kind.is_as_at_now();
    let report = Report {
        kind: request.kind,
        title: words::title(request.kind).0,
        date_from: (!now_only).then(|| range.from.clone()),
        date_to: (!now_only).then(|| range.to.clone()),
        branches: names,
        currency: session.currency.clone(),
        generated_at: session.now.clone(),
        generated_by: session.connection().query_row(
            "SELECT display_name FROM app_user WHERE business_id=?1 AND id=?2",
            params![session.business_id, session.user_id],
            |row| row.get(0),
        )?,
        columns: table.columns.clone(),
        rows: table
            .rows
            .iter()
            .map(|(link, cells)| {
                Ok(ReportRow {
                    link: link.clone(),
                    cells: cells.iter().map(show).collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?,
        totals: table.totals.iter().map(show).collect::<Result<_>>()?,
        notes: table.notes.clone(),
    };
    Ok((report, table))
}

pub fn run_report(db: &Database, actor: &Actor, request: &ReportRequest) -> Result<Report> {
    context::read(db, actor, |session| Ok(build(session, request)?.0))
}

/// A report with its values still typed, for writing a file.
pub struct ReportTable {
    pub report: Report,
    pub rows: Vec<Vec<Cell>>,
    pub totals: Vec<Cell>,
    /// Whole sentences.
    pub notes: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFile {
    pub file_name: String,
    /// CSV text in UTF-8. The file is not encrypted once saved.
    pub content: String,
}

/// One CSV field. Text that a spreadsheet would run as a formula is disarmed.
pub fn csv_field(value: &str, is_text: bool) -> String {
    let value = if is_text && value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([',', '"', '\n', '\r', ';']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv(report: &Report, table: &Table) -> Result<String> {
    let scale = currency_exponent(&report.currency)?;
    let field = |cell: &Cell| match cell {
        Cell::Text(value) => csv_field(value, true),
        // Plain numbers, so a spreadsheet can add them up.
        Cell::Money(minor) => format_scaled(*minor, scale),
        Cell::Quantity(value, scale) => format_scaled(*value, *scale),
        Cell::Count(value) => value.to_string(),
        Cell::Unknown => String::new(),
    };
    let mut lines = vec![
        format!("Report,{}", report.title),
        match (&report.date_from, &report.date_to) {
            (Some(from), Some(to)) => format!("Period,{from},{to}"),
            _ => format!("As at,{}", report.generated_at),
        },
        format!("Branches,{}", csv_field(&report.branches.join("; "), true)),
        format!("Currency,{}", report.currency),
        format!(
            "Generated,{},{}",
            report.generated_at,
            csv_field(&report.generated_by, true)
        ),
        format!(
            "Notes,{}",
            csv_field(
                &report
                    .notes
                    .iter()
                    .map(|code| words::note(code))
                    .collect::<Vec<_>>()
                    .join(" "),
                true
            )
        ),
        String::new(),
        report
            .columns
            .iter()
            .map(|c| c.label)
            .collect::<Vec<_>>()
            .join(","),
    ];
    for (_, cells) in &table.rows {
        lines.push(cells.iter().map(field).collect::<Vec<_>>().join(","));
    }
    if table.totals.iter().any(|t| *t != Cell::Unknown) {
        let mut totals: Vec<String> = table.totals.iter().map(field).collect();
        if totals[0].is_empty() {
            totals[0] = "Total".to_owned();
        }
        lines.push(totals.join(","));
    }
    // The mark makes Excel read the file as UTF-8.
    Ok(format!("\u{feff}{}\r\n", lines.join("\r\n")))
}

/// The name an export will have, without its ending. Also checks that this user
/// may make it.
pub fn file_name(db: &Database, actor: &Actor, request: &ReportRequest) -> Result<String> {
    context::read(db, actor, |session| {
        session.require("report.export", context::Scope::Any)?;
        Ok(name_of(session, &build(session, request)?.0))
    })
}

fn name_of(session: &Session<'_>, report: &Report) -> String {
    let period = match (&report.date_from, &report.date_to) {
        (Some(from), Some(to)) => format!("{from}-to-{to}"),
        _ => session.today.clone(),
    };
    format!("{}-{period}", report.kind.name().replace('_', "-"))
}

/// Builds a report to be saved as a file. Who exported what is audited.
fn export<T>(
    db: &mut Database,
    actor: &Actor,
    request: &ReportRequest,
    work: impl FnOnce(&Session<'_>, Report, Table) -> Result<T>,
) -> Result<T> {
    context::write(db, actor, "Export report", |session| {
        session.require("report.export", context::Scope::Any)?;
        let (report, table) = build(session, request)?;
        let period = match (&report.date_from, &report.date_to) {
            (Some(from), Some(to)) => format!("{from}-to-{to}"),
            _ => session.today.clone(),
        };
        session.audit(
            "report.exported",
            "report",
            None,
            None,
            None,
            None,
            Some(json!({"report": report.kind.name(), "period": period, "branches": report.branches, "rows": report.rows.len()})),
        )?;
        work(session, report, table)
    })
}

/// The same report as a CSV file.
pub fn export_report(
    db: &mut Database,
    actor: &Actor,
    request: &ReportRequest,
) -> Result<ReportFile> {
    export(db, actor, request, |session, report, table| {
        Ok(ReportFile {
            file_name: format!("{}.csv", name_of(session, &report)),
            content: csv(&report, &table)?,
        })
    })
}

/// The same report for an Excel file.
pub fn export_table(
    db: &mut Database,
    actor: &Actor,
    request: &ReportRequest,
) -> Result<ReportTable> {
    export(db, actor, request, |_, report, table| {
        Ok(ReportTable {
            notes: report.notes.iter().map(|code| words::note(code)).collect(),
            rows: table.rows.into_iter().map(|(_, cells)| cells).collect(),
            totals: table.totals,
            report,
        })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportChoice {
    pub kind: ReportKind,
    pub title: &'static str,
    pub group: &'static str,
    /// Takes no period.
    pub as_at_now: bool,
}

/// The reports this user may open for at least one branch.
pub fn available_reports(db: &Database, actor: &Actor) -> Result<Vec<ReportChoice>> {
    context::read(db, actor, |session| {
        Ok(ALL_REPORTS
            .into_iter()
            .filter(|kind| {
                let (all, branches) = session.branches_with_all(kind.permissions());
                all || branches != "[]"
            })
            .map(|kind| {
                let (title, group) = words::title(kind);
                ReportChoice {
                    kind,
                    title,
                    group,
                    as_at_now: kind.is_as_at_now(),
                }
            })
            .collect())
    })
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn exported_text_cannot_become_a_formula() {
        assert_eq!(csv_field("=1+1", true), "'=1+1");
        assert_eq!(csv_field("@SUM(A1)", true), "'@SUM(A1)");
        assert_eq!(csv_field("-5", false), "-5");
        assert_eq!(csv_field("Juma, \"Big\"", true), "\"Juma, \"\"Big\"\"\"");
    }
}
