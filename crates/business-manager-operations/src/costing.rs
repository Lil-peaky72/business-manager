//! What stock and sold goods cost, worked out from the ledger when asked for.
//!
//! The owner chooses the method: a moving weighted average, or first in, first
//! out (FIFO). Both look at the whole business, not one branch. Nothing here is
//! stored, so changing the method changes no records, only the answer.
//!
//! Costs come only from what was typed on openings, receipts and deliveries.
//! Goods that came in without a cost have an unknown cost: with the average,
//! until the product's stock next runs out; with FIFO, until those goods are
//! gone. An unknown cost is reported as unknown, never as zero.

use std::collections::{HashMap, VecDeque};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::amounts::{line_amount, share_of};
use crate::{OpsError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    MovingAverage,
    Fifo,
}

impl Method {
    pub fn code(self) -> &'static str {
        match self {
            Self::MovingAverage => "moving_average",
            Self::Fifo => "fifo",
        }
    }

    /// The database allows only the two codes.
    pub fn from_code(code: &str) -> Self {
        if code == "fifo" {
            Self::Fifo
        } else {
            Self::MovingAverage
        }
    }

    /// The note a report carries, so a printed figure says how it was made.
    pub fn note(self) -> &'static str {
        match self {
            Self::MovingAverage => "cost_moving_average",
            Self::Fifo => "cost_fifo",
        }
    }
}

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

#[derive(Debug)]
pub struct Costs {
    pub method: Method,
    pub held: HashMap<String, Held>,
    pub issues: Vec<Issue>,
}

impl Costs {
    /// For someone who may not see costs.
    pub fn hidden() -> Self {
        Self {
            method: Method::MovingAverage,
            held: HashMap::new(),
            issues: Vec::new(),
        }
    }

    /// Value of part of a product's stock, such as one location's share of it.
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

/// Goods that came in together, oldest first.
struct Layer {
    /// The movement that brought them.
    id: String,
    quantity: i64,
    cost: Option<i64>,
}

#[derive(Default)]
struct Layers {
    layers: VecDeque<Layer>,
    /// Below zero when more left than was recorded as coming in.
    quantity: i64,
}

impl Layers {
    /// Leaves out what an earlier shortage already used up.
    fn arriving(&mut self, id: &str, quantity: i64, cost: Option<i64>) -> Result<Option<Layer>> {
        let used = quantity.min((-self.quantity).max(0));
        self.quantity += quantity;
        let rest = quantity - used;
        if rest == 0 {
            return Ok(None);
        }
        Ok(Some(Layer {
            id: id.to_owned(),
            quantity: rest,
            cost: cost.map(|c| share_of(c, rest, quantity)).transpose()?,
        }))
    }

    fn put(&mut self, id: &str, quantity: i64, cost: Option<i64>) -> Result<()> {
        let layer = self.arriving(id, quantity, cost)?;
        self.layers.extend(layer);
        Ok(())
    }

    /// Goods that had left come back to where they were: the front.
    fn put_back(&mut self, id: &str, quantity: i64, cost: Option<i64>) -> Result<()> {
        if let Some(layer) = self.arriving(id, quantity, cost)? {
            self.layers.push_front(layer);
        }
        Ok(())
    }

    fn take(&mut self, quantity: i64) -> Result<Option<i64>> {
        self.quantity -= quantity;
        let mut wanted = quantity;
        // Nothing recorded to take from: the cost is not known.
        let mut cost = (!self.layers.is_empty()).then_some(0);
        while wanted > 0 {
            let Some(layer) = self.layers.front_mut() else {
                break;
            };
            let taken = wanted.min(layer.quantity);
            let part = layer
                .cost
                .map(|c| share_of(c, taken, layer.quantity))
                .transpose()?;
            layer.quantity -= taken;
            layer.cost = layer.cost.zip(part).map(|(c, p)| c - p);
            cost = cost.zip(part).map(|(c, p)| c + p);
            wanted -= taken;
            if layer.quantity == 0 {
                self.layers.pop_front();
            }
        }
        Ok(cost)
    }

    /// Undoes an arrival: what is left of it goes first, then the oldest.
    fn undo(&mut self, id: &str, quantity: i64) -> Result<()> {
        if let Some(at) = self.layers.iter().position(|layer| layer.id == id) {
            let layer = self.layers.remove(at).expect("found above");
            self.layers.push_front(layer);
        }
        self.take(quantity)?;
        Ok(())
    }

    fn value(&self) -> Option<i64> {
        self.layers
            .iter()
            .try_fold(0, |sum, layer| layer.cost.map(|c| sum + c))
    }
}

/// One product's stock under the chosen method.
enum Stock {
    Average(Pool),
    Fifo(Layers),
}

impl Stock {
    fn new(method: Method) -> Self {
        match method {
            Method::MovingAverage => Self::Average(Pool::default()),
            Method::Fifo => Self::Fifo(Layers::default()),
        }
    }

    fn put(&mut self, id: &str, quantity: i64, cost: Option<i64>) -> Result<()> {
        match self {
            Self::Average(pool) => pool.put(quantity, cost),
            Self::Fifo(layers) => layers.put(id, quantity, cost)?,
        }
        Ok(())
    }

    fn put_back(&mut self, id: &str, quantity: i64, cost: Option<i64>) -> Result<()> {
        match self {
            Self::Average(pool) => pool.put(quantity, cost),
            Self::Fifo(layers) => layers.put_back(id, quantity, cost)?,
        }
        Ok(())
    }

    fn take(&mut self, quantity: i64) -> Result<Option<i64>> {
        match self {
            Self::Average(pool) => pool.take(quantity),
            Self::Fifo(layers) => layers.take(quantity),
        }
    }

    fn undo(&mut self, id: Option<&str>, quantity: i64, cost: Option<i64>) -> Result<()> {
        match self {
            Self::Average(pool) => pool.remove(quantity, cost),
            Self::Fifo(layers) => layers.undo(id.unwrap_or_default(), quantity)?,
        }
        Ok(())
    }

    fn held(&self) -> Held {
        match self {
            Self::Average(pool) => Held {
                quantity: pool.quantity,
                value: pool.value,
            },
            Self::Fifo(layers) => Held {
                quantity: layers.quantity,
                value: layers.value(),
            },
        }
    }

    /// Goods found by a count are taken to cost what the rest cost on average.
    fn share(&self, quantity: i64) -> Result<Option<i64>> {
        match self.held() {
            Held {
                quantity: held,
                value: Some(value),
            } if held > 0 => share_of(value, quantity, held).map(Some),
            _ => Ok(None),
        }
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
    let method: String = connection.query_row(
        "SELECT costing_method FROM business WHERE id=?1",
        [business_id],
        |row| row.get(0),
    )?;
    let method = Method::from_code(&method);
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
    let mut pools: HashMap<String, Stock> = HashMap::new();
    // What each movement was worth, so a reversal undoes exactly that.
    let mut worth: HashMap<String, Option<i64>> = HashMap::new();
    // Quantity and cost per sale line, for returns.
    let mut sold: HashMap<String, (i64, Option<i64>)> = HashMap::new();
    // Quantity and cost on the way, per transfer line.
    let mut transit: HashMap<String, Pool> = HashMap::new();
    let mut costs = Costs {
        method,
        ..Costs::hidden()
    };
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
        let pool = pools
            .entry(row.product_id.clone())
            .or_insert_with(|| Stock::new(method));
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
                pool.put(&row.id, size, cost)?;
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
                pool.put_back(&row.id, size, cost)?;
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
                pool.put_back(&row.id, size, cost)?;
                cost
            }
            "reversal" => {
                let cost = row
                    .reverses_id
                    .as_ref()
                    .and_then(|id| worth.get(id).copied())
                    .flatten();
                if row.quantity > 0 {
                    pool.put_back(&row.id, size, cost)?;
                    transit.remove(&row.source_line_id);
                } else {
                    pool.undo(row.reverses_id.as_deref(), size, cost)?;
                }
                cost
            }
            "adjustment" if row.quantity > 0 => {
                let cost = pool.share(size)?;
                pool.put(&row.id, size, cost)?;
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
        .map(|(product, stock)| (product, stock.held()))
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

    #[test]
    fn first_in_is_first_out() {
        let mut layers = Layers::default();
        layers.put("a", 10, Some(1000)).unwrap();
        layers.put("b", 10, Some(2000)).unwrap();
        // Ten at 100, then two at 200.
        assert_eq!(layers.take(12).unwrap(), Some(1400));
        assert_eq!((layers.quantity, layers.value()), (8, Some(1600)));
        // Three of those come back and are the next to go again.
        layers.put_back("r", 3, Some(350)).unwrap();
        assert_eq!(layers.take(3).unwrap(), Some(350));
        assert_eq!(layers.take(8).unwrap(), Some(1600));
        assert_eq!((layers.quantity, layers.value()), (0, Some(0)));
    }

    #[test]
    fn fifo_keeps_an_unknown_cost_to_its_own_goods() {
        let mut layers = Layers::default();
        layers.put("a", 2, Some(200)).unwrap();
        layers.put("b", 1, None).unwrap();
        layers.put("c", 2, Some(500)).unwrap();
        assert_eq!(layers.value(), None);
        assert_eq!(layers.take(2).unwrap(), Some(200));
        assert_eq!(layers.take(2).unwrap(), None);
        assert_eq!(layers.take(1).unwrap(), Some(250));
    }

    #[test]
    fn fifo_undoes_the_right_delivery_and_survives_a_shortage() {
        let mut layers = Layers::default();
        layers.put("a", 5, Some(500)).unwrap();
        layers.put("b", 5, Some(1000)).unwrap();
        layers.undo("b", 5).unwrap();
        assert_eq!((layers.quantity, layers.value()), (5, Some(500)));
        // Two branches sold the same goods before they heard of each other.
        assert_eq!(layers.take(7).unwrap(), Some(500));
        assert_eq!(layers.take(1).unwrap(), None);
        layers.put("c", 10, Some(1000)).unwrap();
        assert_eq!((layers.quantity, layers.value()), (7, Some(700)));
    }
}
