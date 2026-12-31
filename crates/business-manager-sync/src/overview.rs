//! What every branch sold and holds, for the owner. The service adds it up from
//! what each branch sent; nothing is stored here.

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::amounts::{currency_exponent, format_money, format_scaled};
use business_manager_operations::{OpsError, context};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::engine::{Link, link};
use crate::{Result, Store};

const PRODUCTS: usize = 50;

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Figures {
    branch_id: String,
    sales: i64,
    sold_minor: i64,
    returned_minor: i64,
    cash_minor: i64,
    bank_minor: i64,
    mobile_money_minor: i64,
    last_sale_at: Option<String>,
    last_seen_at: Option<String>,
}

/// Amounts are formatted, as everywhere on the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchRow {
    pub branch_id: String,
    pub name: String,
    /// The branch of this computer.
    pub is_here: bool,
    pub sales: i64,
    pub sold: String,
    pub returned: String,
    pub net: String,
    pub cash: String,
    pub bank: String,
    pub mobile_money: String,
    /// The last sale in the period.
    pub last_sale_at: Option<String>,
    /// `None` when no computer of this branch ever sent anything.
    pub last_seen_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllBranches {
    pub currency: String,
    pub branches: Vec<BranchRow>,
    pub total: BranchRow,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchName {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductStock {
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    /// One for each branch, in the order of `branches`.
    pub quantities: Vec<String>,
    pub total: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockEverywhere {
    pub branches: Vec<BranchName>,
    pub products: Vec<ProductStock>,
    /// There are more products like this than are shown.
    pub more: bool,
}

struct Here {
    link: Link,
    currency: String,
    branch_id: String,
    branches: Vec<BranchName>,
}

/// Only the owner. The service answers only the first computer of the business.
fn here(db: &Database, actor: &Actor) -> Result<Here> {
    let (currency, branch_id, branches) = context::read(db, actor, |session| {
        if !session.is_owner {
            return Err(OpsError::denied("owner"));
        }
        let mut statement = session
            .connection()
            .prepare("SELECT id,name FROM branch ORDER BY lower(name)")?;
        let branches = statement
            .query_map([], |row| {
                Ok(BranchName {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok((
            session.currency.clone(),
            session.device_branch_id.clone(),
            branches,
        ))
    })?;
    Ok(Here {
        link: link(db)?,
        currency,
        branch_id,
        branches,
    })
}

fn valid_day(field: &'static str, day: &str) -> Result<()> {
    let shape = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if shape {
        Ok(())
    } else {
        Err(OpsError::invalid(field, "Choose a date.").into())
    }
}

/// Sales from `from` to `to`, both included, and the money there is now.
pub fn all_branches(
    store: &impl Store,
    actor: &Actor,
    client: &Client,
    from: &str,
    to: &str,
) -> Result<AllBranches> {
    valid_day("dateFrom", from)?;
    valid_day("dateTo", to)?;
    let here = store.with(|db| here(db, actor))?;
    let figures: Vec<Figures> = client.call(
        "GET",
        &format!("/v1/branches?from={from}&to={to}"),
        &here.link.device_id,
        &(),
        &here.link.trusted,
    )?;
    currency_exponent(&here.currency)?;
    let row = |name: String, is_here: bool, f: &Figures| -> Result<BranchRow> {
        let money = |minor: i64| format_money(minor, &here.currency);
        Ok(BranchRow {
            branch_id: f.branch_id.clone(),
            name,
            is_here,
            sales: f.sales,
            sold: money(f.sold_minor)?,
            returned: money(f.returned_minor)?,
            net: money(f.sold_minor - f.returned_minor)?,
            cash: money(f.cash_minor)?,
            bank: money(f.bank_minor)?,
            mobile_money: money(f.mobile_money_minor)?,
            last_sale_at: f.last_sale_at.clone(),
            last_seen_at: f.last_seen_at.clone(),
        })
    };
    let mut total = Figures::default();
    let mut branches = Vec::new();
    for BranchName { id, name } in &here.branches {
        // A branch made a moment ago may not have reached the service yet.
        let found = figures.iter().find(|f| f.branch_id == *id);
        let f = found.cloned().unwrap_or_else(|| Figures {
            branch_id: id.clone(),
            ..Figures::default()
        });
        total.sales += f.sales;
        total.sold_minor += f.sold_minor;
        total.returned_minor += f.returned_minor;
        total.cash_minor += f.cash_minor;
        total.bank_minor += f.bank_minor;
        total.mobile_money_minor += f.mobile_money_minor;
        branches.push(row(name.clone(), *id == here.branch_id, &f)?);
    }
    Ok(AllBranches {
        total: row(String::new(), false, &total)?,
        branches,
        currency: here.currency.clone(),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnHand {
    product_id: String,
    branch_id: String,
    on_hand: i64,
}

/// How much of the products like `search` each branch has now.
pub fn stock_everywhere(
    store: &impl Store,
    actor: &Actor,
    client: &Client,
    search: &str,
) -> Result<StockEverywhere> {
    struct Product {
        id: String,
        sku: String,
        name: String,
        unit: String,
        scale: u32,
    }
    let (here, mut products) = store.with(|db| -> Result<(Here, Vec<Product>)> {
        let here = here(db, actor)?;
        let like = format!("%{}%", search.trim().replace(['%', '_', '\\'], " "));
        let products = db.read(|c| {
            c.prepare(
                "SELECT p.id,p.sku,p.name,u.symbol,p.qty_scale FROM product p JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
                 WHERE p.is_active=1 AND (p.name LIKE ?1 OR p.sku LIKE ?1) ORDER BY lower(p.name) LIMIT ?2",
            )?
            .query_map(params![like, (PRODUCTS + 1) as i64], |row| {
                Ok(Product { id: row.get(0)?, sku: row.get(1)?, name: row.get(2)?, unit: row.get(3)?, scale: row.get(4)? })
            })?
            .collect::<rusqlite::Result<_>>()
        })?;
        Ok((here, products))
    })?;
    let more = products.len() > PRODUCTS;
    products.truncate(PRODUCTS);
    let held: Vec<OnHand> = if products.is_empty() {
        Vec::new()
    } else {
        let ids: Vec<&str> = products.iter().map(|p| p.id.as_str()).collect();
        client.call(
            "GET",
            &format!("/v1/stock?products={}", ids.join(",")),
            &here.link.device_id,
            &(),
            &here.link.trusted,
        )?
    };
    let products = products
        .into_iter()
        .map(|p| {
            let of = |branch: &str| {
                held.iter()
                    .filter(|h| h.product_id == p.id && h.branch_id == branch)
                    .map(|h| h.on_hand)
                    .sum::<i64>()
            };
            let each: Vec<i64> = here.branches.iter().map(|b| of(&b.id)).collect();
            ProductStock {
                quantities: each.iter().map(|q| format_scaled(*q, p.scale)).collect(),
                total: format_scaled(each.iter().sum(), p.scale),
                product_id: p.id,
                sku: p.sku,
                name: p.name,
                unit: p.unit,
            }
        })
        .collect();
    Ok(StockEverywhere {
        branches: here.branches,
        products,
        more,
    })
}
