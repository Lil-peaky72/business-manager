//! How the program behaves with years of records. Slow to prepare, so run it by
//! hand: `SALES=50000 cargo test --release --test scale -- --ignored --nocapture`

mod common;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::reports::{self, ReportRequest};
use business_manager_operations::sales::{
    self, PostSaleInput, SaleFilter, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::stock::{self, BalanceFilter, DocumentType};
use business_manager_operations::{context, insight};
use common::*;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

static SLOW: Mutex<Option<HashMap<String, (Duration, u32)>>> = Mutex::new(None);

fn profile(event: TraceEvent<'_>) {
    if let TraceEvent::Profile(statement, time) = event
        && let Some(map) = SLOW.lock().unwrap().as_mut()
    {
        let entry = map.entry(statement.sql().into_owned()).or_default();
        entry.0 += time;
        entry.1 += 1;
    }
}

fn watch(w: &World) {
    *SLOW.lock().unwrap() = Some(HashMap::new());
    w.db.read(|c| {
        // SAFETY: the same open handle, used only here and never closed twice.
        let mut same = unsafe { rusqlite::Connection::from_handle(c.handle()) }?;
        same.trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(profile))?;
        std::mem::forget(same);
        Ok(())
    })
    .unwrap();
}

fn slowest(count: usize) {
    let mut all: Vec<_> = SLOW.lock().unwrap().take().unwrap().into_iter().collect();
    all.sort_by_key(|(_, (time, _))| std::cmp::Reverse(*time));
    for (sql, (time, times)) in all.into_iter().take(count) {
        let sql: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let sql: String = sql.chars().take(230).collect();
        println!(
            "      {:>7.1} ms {times:>4}x  {sql}",
            time.as_secs_f64() * 1000.0
        );
    }
}

fn timed<T>(w: &mut World, name: &str, slow: bool, work: impl FnOnce(&mut World) -> T) -> T {
    if slow {
        watch(w);
    }
    let start = Instant::now();
    let result = work(w);
    let took = start.elapsed();
    println!("  {name}: {:.0} ms", took.as_secs_f64() * 1000.0);
    if slow {
        slowest(4);
    }
    result
}

#[test]
#[ignore = "slow; see the top of this file"]
fn years_of_sales_stay_quick() {
    let wanted: usize = std::env::var("SALES").map_or(5000, |v| v.parse().unwrap());
    let slow = std::env::var("PROFILE").is_ok();
    let mut w = world();
    let owner = w.owner.clone();
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let units: Vec<String> = (0..60)
        .map(|i| {
            let (_, piece, _) = w.product(&format!("P{i:03}"));
            pricing::set_price(
                &mut w.db,
                &owner,
                &format!("price-{i:06}"),
                &PriceInput {
                    product_unit_id: piece.clone(),
                    min_quantity: None,
                    unit_price: "1000".into(),
                    valid_from: today.clone(),
                    valid_to: None,
                },
            )
            .unwrap();
            piece
        })
        .collect();
    let lines = units
        .iter()
        .map(|unit| {
            let mut line = line(unit, "9000000");
            line.unit_cost = Some("700".into());
            line
        })
        .collect();
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, lines),
    )
    .unwrap();

    let sell = |w: &mut World, n: usize| {
        let lines = (0..4)
            .map(|k| SaleLineInput {
                product_unit_id: units[(n * 7 + k * 13) % 60].clone(),
                quantity: "2".into(),
                unit_price: None,
                discount: None,
            })
            .collect();
        let owner = w.owner.clone();
        sales::post_sale(
            &mut w.db,
            &owner,
            &format!("sale-{n:08}"),
            &PostSaleInput {
                draft: None,
                sale: Some(SaleInput {
                    location_id: store.clone(),
                    customer_id: None,
                    note: None,
                    lines,
                }),
                expected_total: "8000".into(),
                use_credit: None,
                payment: Some(SalePayment {
                    amount: "8000".into(),
                    tender: Tender {
                        method: Method::Cash,
                        reference: None,
                        account_id: None,
                        allow_repeated_reference: false,
                    },
                }),
            },
        )
        .unwrap();
    };
    let start = Instant::now();
    for n in 0..wanted {
        sell(&mut w, n);
    }
    println!(
        "{wanted} sales, {:.1} ms each on average",
        start.elapsed().as_secs_f64() * 1000.0 / wanted as f64
    );
    timed(&mut w, "20 more sales", slow, |w| {
        for n in wanted..wanted + 20 {
            sell(w, n);
        }
    });
    timed(&mut w, "dashboard", slow, |w| {
        insight::dashboard(&w.db, &owner).unwrap()
    });
    timed(&mut w, "alerts", slow, |w| {
        insight::alerts(&w.db, &owner).unwrap()
    });
    timed(&mut w, "search", slow, |w| {
        insight::search(&w.db, &owner, "P01").unwrap()
    });
    timed(&mut w, "sales list", slow, |w| {
        sales::list_sales(&w.db, &owner, &SaleFilter::default()).unwrap()
    });
    timed(&mut w, "stock list", slow, |w| {
        stock::list_balances(&w.db, &owner, &BalanceFilter::default()).unwrap()
    });
    for kind in reports::ALL_REPORTS {
        let dates = (!kind.is_as_at_now()).then(|| today.clone());
        let request = ReportRequest {
            kind,
            date_from: dates.clone(),
            date_to: dates,
            branch_id: None,
        };
        timed(&mut w, &format!("report {kind:?}"), slow, |w| {
            reports::run_report(&w.db, &owner, &request).unwrap()
        });
    }
    timed(&mut w, "system health", slow, |w| {
        insight::system_health(&w.db, &owner).unwrap()
    });
    w.db.checkpoint().unwrap();
    println!(
        "  file: {} MB",
        std::fs::metadata(path(&w.dir)).unwrap().len() / 1_000_000
    );
}
