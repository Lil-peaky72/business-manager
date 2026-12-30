//! What stock and sold goods cost, worked out from the ledger when asked for.
//!
//! The owner has not chosen a costing method (D-27). Until then this applies the
//! recommended one, a moving weighted average over the whole business, and every
//! figure from it is an estimate that says so. Nothing here is stored, so
//! choosing another method later changes no records.
//!
//! Costs come only from what was typed on openings, receipts and deliveries.
//! Goods that came in without a cost make their product's cost unknown until
//! its stock next runs out. An unknown cost is reported as unknown, never as zero.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use crate::amounts::{line_amount, share_of};
use crate::{OpsError, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub quantity: i64,
    /// `None` when part of it came in without a cost.
    pub value: Option<i64>,
}

/// Goods leaving for good: sold, or lost, or (negative) brought back by a customer.
#[derive(Debug, Clone)]
pub struct Issue {
    pub product_id: String,
    pub branch_id: String,
    pub business_date: String,
    /// `sale`, `sale_return`, `adjustment` or `transfer_loss`.
    pub kind: &'static str,
    /// Signed: positive is a cost to the business.
    pub cost: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Costs {
    pub held: HashMap<String, Held>,
    pub issues: Vec<Issue>,
}

impl Costs {
    /// Value of part of a product's stock at its average cost.
    pub fn value_of(&self, product_id: &str, quantity: i64) -> Result<Option<i64>> {
        match self.held.get(product_id) {
            Some(Held {
                quantity: total,
                value: Some(value),
            }) if *total > 0 => share_of(*value, quantity, *total).map(Some),
            Some(Held { value: Some(_), .. }) if quantity == 0 => Ok(Some(0)),
            _ => Ok(None),
        }
    }
}

#[derive(Default)]
struct Pool {
    quantity: i64,
    value: Option<i64>,
}

impl Pool {
    fn put(&mut self, quantity: i64, cost: Option<i64>) {
        if self.quantity == 0 {
            self.value = Some(0);
        }
        self.quantity += quantity;
        self.value = self.value.zip(cost).map(|(v, c)| v + c);
    }

    /// Takes goods out at the average cost; the last unit takes whatever is left.
    fn take(&mut self, quantity: i64) -> Result<Option<i64>> {
        let cost = match self.value {
            Some(value) if self.quantity > 0 => {
                Some(share_of(value, quantity.min(self.quantity), self.quantity)?)
            }
            _ => None,
        };
        self.remove(quantity, cost);
        Ok(cost)
    }

    fn remove(&mut self, quantity: i64, cost: Option<i64>) {
        self.quantity -= quantity;
        self.value = if self.quantity == 0 {
            Some(0)
        } else {
            self.value.zip(cost).map(|(v, c)| (v - c).max(0))
        };
    }
}

struct Row {
    id: String,
    product_id: String,
    branch_id: String,
    business_date: String,
    quantity: i64,
    kind: String,
    source_line_id: String,
    reverses_id: Option<String>,
    /// Cost per unit and that unit's conversion, for goods that came in.
    unit_cost: Option<i64>,
    factor: (i64, i64),
    scale: u32,
    /// The sale line a return belongs to, or the transfer line behind a movement.
    origin: Option<String>,
}

/// Replays the whole ledger in the order it happened.
pub fn replay(connection: &Connection, business_id: &str) -> Result<Costs> {
    let mut statement = connection.prepare(
        "SELECT m.id,m.product_id,m.branch_id,m.business_date,m.qty_base,m.movement_type,m.source_line_id,m.reverses_id,
                COALESCE(d.unit_cost_minor,g.unit_cost_minor),COALESCE(d.factor_num,g.factor_num,1),
                COALESCE(d.factor_den,g.factor_den,1),p.qty_scale,
                COALESCE(r.sale_line_id,t.transfer_line_id)
         FROM stock_movement m
         JOIN product p ON p.business_id=m.business_id AND p.id=m.product_id
         LEFT JOIN stock_document_line d ON m.source_type='stock_document' AND d.business_id=m.business_id AND d.id=m.source_line_id
         LEFT JOIN goods_receipt_line g ON m.source_type='goods_receipt' AND g.business_id=m.business_id AND g.id=m.source_line_id
         LEFT JOIN sale_return_line r ON m.source_type='sale_return' AND r.business_id=m.business_id AND r.id=m.source_line_id
         LEFT JOIN stock_transfer_receipt_line t ON m.source_type='stock_transfer_receipt' AND t.business_id=m.business_id AND t.id=m.source_line_id
         WHERE m.business_id=?1 ORDER BY m.rowid",
    )?;
    let mut rows = statement.query(params![business_id])?;
    let mut pools: HashMap<String, Pool> = HashMap::new();
    // What each movement was worth, so a reversal undoes exactly that.
    let mut worth: HashMap<String, Option<i64>> = HashMap::new();
    // Quantity and cost per sale line, for returns.
    let mut sold: HashMap<String, (i64, Option<i64>)> = HashMap::new();
    // Quantity and cost on the way, per transfer line.
    let mut transit: HashMap<String, Pool> = HashMap::new();
    let mut costs = Costs::default();
    while let Some(row) = rows.next()? {
        let row = Row {
            id: row.get(0)?,
            product_id: row.get(1)?,
            branch_id: row.get(2)?,
            business_date: row.get(3)?,
            quantity: row.get(4)?,
            kind: row.get(5)?,
            source_line_id: row.get(6)?,
            reverses_id: row.get(7)?,
            unit_cost: row.get(8)?,
            factor: (row.get(9)?, row.get(10)?),
            scale: row.get(11)?,
            origin: row.get(12)?,
        };
        let pool = pools.entry(row.product_id.clone()).or_default();
        let size = row.quantity.abs();
        let issue = |kind, cost| Issue {
            product_id: row.product_id.clone(),
            branch_id: row.branch_id.clone(),
            business_date: row.business_date.clone(),
            kind,
            cost,
        };
        let value = match row.kind.as_str() {
            "opening" | "receipt" => {
                let cost = row
                    .unit_cost
                    .map(|c| line_amount(c, size, row.factor.0, row.factor.1, row.scale))
                    .transpose()?;
                pool.put(size, cost);
                cost
            }
            "sale" => {
                let cost = pool.take(size)?;
                sold.insert(row.source_line_id.clone(), (size, cost));
                costs.issues.push(issue("sale", cost));
                cost
            }
            "sale_return" => {
                let cost = match row.origin.as_ref().and_then(|line| sold.get(line)) {
                    Some((quantity, Some(cost))) => Some(share_of(*cost, size, *quantity)?),
                    _ => None,
                };
                pool.put(size, cost);
                costs.issues.push(issue("sale_return", cost.map(|c| -c)));
                cost
            }
            "supplier_return" => pool.take(size)?,
            "transfer_out" => {
                let cost = pool.take(size)?;
                transit
                    .entry(row.source_line_id.clone())
                    .or_default()
                    .put(size, cost);
                cost
            }
            "transfer_in" => {
                let cost = match row.origin.as_ref().and_then(|line| transit.get_mut(line)) {
                    Some(on_the_way) => on_the_way.take(size)?,
                    None => None,
                };
                pool.put(size, cost);
                cost
            }
            "reversal" => {
                let cost = row
                    .reverses_id
                    .as_ref()
                    .and_then(|id| worth.get(id).copied())
                    .flatten();
                if row.quantity > 0 {
                    pool.put(size, cost);
                    transit.remove(&row.source_line_id);
                } else {
                    pool.remove(size, cost);
                }
                cost
            }
            // A count or correction. Extra goods are taken to cost the average.
            "adjustment" if row.quantity > 0 => {
                let cost = match pool.value {
                    Some(value) if pool.quantity > 0 => Some(share_of(value, size, pool.quantity)?),
                    _ => None,
                };
                pool.put(size, cost);
                costs.issues.push(issue("adjustment", cost.map(|c| -c)));
                cost
            }
            "adjustment" => {
                let cost = pool.take(size)?;
                costs.issues.push(issue("adjustment", cost));
                cost
            }
            other => {
                return Err(OpsError::Storage(format!("unknown movement type {other}")));
            }
        };
        worth.insert(row.id, value);
    }
    // Goods that left on a finished transfer and never arrived in good condition.
    let mut lost = connection.prepare(
        "SELECT n.id,n.product_id,l.branch_id,COALESCE(max(r.business_date),t.business_date)
         FROM stock_transfer t
         JOIN stock_transfer_line n ON n.business_id=t.business_id AND n.transfer_id=t.id
         JOIN location l ON l.business_id=t.business_id AND l.id=t.from_location_id
         LEFT JOIN stock_transfer_receipt r ON r.business_id=t.business_id AND r.transfer_id=t.id
         WHERE t.business_id=?1 AND t.status='completed' GROUP BY n.id ORDER BY n.rowid",
    )?;
    let mut rows = lost.query([business_id])?;
    while let Some(row) = rows.next()? {
        let line: String = row.get(0)?;
        if let Some(missing) = transit.get(&line).filter(|pool| pool.quantity > 0) {
            costs.issues.push(Issue {
                product_id: row.get(1)?,
                branch_id: row.get(2)?,
                business_date: row.get(3)?,
                kind: "transfer_loss",
                cost: missing.value,
            });
        }
    }
    costs.held = pools
        .into_iter()
        .map(|(product, pool)| {
            (
                product,
                Held {
                    quantity: pool.quantity,
                    value: pool.value,
                },
            )
        })
        .collect();
    Ok(costs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_average_moves_with_each_purchase_and_ends_at_nothing() {
        let mut pool = Pool::default();
        pool.put(10, Some(1000));
        pool.put(10, Some(2000));
        assert_eq!(pool.take(5).unwrap(), Some(750));
        assert_eq!(pool.take(7).unwrap(), Some(1050));
        assert_eq!(pool.take(3).unwrap(), Some(450));
        // 3000 - 750 - 1050 - 450 leaves 750 for the last five.
        assert_eq!(pool.take(5).unwrap(), Some(750));
        assert_eq!((pool.quantity, pool.value), (0, Some(0)));
    }

    #[test]
    fn a_missing_cost_spreads_until_the_stock_runs_out() {
        let mut pool = Pool::default();
        pool.put(10, Some(1000));
        pool.put(1, None);
        assert_eq!(pool.take(4).unwrap(), None);
        assert_eq!(pool.take(7).unwrap(), None);
        pool.put(2, Some(400));
        assert_eq!(pool.take(1).unwrap(), Some(200));
    }

    #[test]
    fn rounding_never_loses_a_cent() {
        let mut pool = Pool::default();
        pool.put(3, Some(100));
        let taken: i64 = (0..3).map(|_| pool.take(1).unwrap().unwrap()).sum();
        assert_eq!(taken, 100);
    }
}
