//! Reports against figures worked out by hand, and against each other.

mod common;
#[path = "common/firm.rs"]
mod firm;

use bm_core::actor::Actor;
use business_manager_operations::costing::Method;
use business_manager_operations::reports::{self, ALL_REPORTS, Report, ReportKind, ReportRequest};
use business_manager_operations::transfers::{self, TransferInput, TransferLineInput};
use business_manager_operations::{
    OpsError, customers, insight, locations, money, settings, suppliers,
};
use firm::*;

/// One cell by its row's first text cell and the column's key.
fn cell(report: &Report, row: &str, column: &str) -> Option<String> {
    let index = report.columns.iter().position(|c| c.key == column).unwrap();
    report
        .rows
        .iter()
        .find(|r| r.cells[0].as_deref() == Some(row))
        .unwrap_or_else(|| panic!("no row {row} in {report:?}"))
        .cells[index]
        .clone()
}

fn choices(f: &Firm, actor: &Actor) -> Vec<ReportKind> {
    let found = reports::available_reports(&f.w.db, actor).unwrap();
    found.into_iter().map(|choice| choice.kind).collect()
}

fn total(report: &Report, column: &str) -> Option<String> {
    let index = report.columns.iter().position(|c| c.key == column).unwrap();
    report.totals[index].clone()
}

fn yes(value: &str) -> Option<String> {
    Some(value.to_owned())
}

#[test]
fn profit_uses_the_moving_average_and_agrees_with_stock_value() {
    let mut f = firm();
    f.deliver("receipt-0001", "10", Some("100")); // 1,000
    f.deliver("receipt-0002", "10", Some("200")); // 2,000, average 150
    let sale = f.sell("sale-000001", "8", "2400", Some("2400")); // costs 1,200
    f.give_back("return-00001", &sale, "2"); // 300 comes back
    f.adjust("adjust-00001", "4", "decrease"); // loses 600
    f.expense("expense-0001", "250");

    let profit = f.run(ReportKind::Profit);
    let line = |name| cell(&profit, name, "amount");
    assert_eq!(line("Sales"), yes("2,400"));
    assert_eq!(line("Net sales"), yes("1,800"));
    assert_eq!(line("Cost of goods sold"), yes("-900"));
    assert_eq!(line("Gross profit"), yes("900"));
    assert_eq!(line("Stock losses"), yes("-600"));
    assert_eq!(line("Expenses"), yes("-250"));
    assert_eq!(line("Estimated profit"), yes("50"));
    assert!(profit.notes.contains(&"cost_moving_average"));
    // Bought 3,000 less 900 sold less 600 lost leaves 1,500 on the shelf.
    let stock = f.run(ReportKind::StockOnHand);
    assert_eq!(cell(&stock, "OIL", "onHand"), yes("10"));
    assert_eq!(total(&stock, "estimatedValue"), yes("1,500"));

    // First in, first out: the same records, another answer, and nothing lost.
    let staff = f.w.staff("said", "Store Manager", None);
    refused!(
        settings::set_costing_method(&mut f.w.db, &staff, Method::Fifo),
        OpsError::Denied { .. }
    );
    let now = settings::set_costing_method(&mut f.w.db, &f.owner, Method::Fifo).unwrap();
    assert_eq!(now.costing_method, Method::Fifo);
    let profit = f.run(ReportKind::Profit);
    // Eight sold at 100, two of them back, then four lost at 100.
    assert_eq!(cell(&profit, "Cost of goods sold", "amount"), yes("-600"));
    assert_eq!(cell(&profit, "Stock losses", "amount"), yes("-400"));
    assert_eq!(cell(&profit, "Estimated profit", "amount"), yes("550"));
    assert!(profit.notes.contains(&"cost_fifo"));
    // 3,000 less 600 less 400: the ten bought later at 200.
    let stock = f.run(ReportKind::StockOnHand);
    assert_eq!(total(&stock, "estimatedValue"), yes("2,000"));
    settings::set_costing_method(&mut f.w.db, &f.owner, Method::MovingAverage).unwrap();
    assert_eq!(f.w.audit_count("business.costing_changed"), 2);
    let profit = f.run(ReportKind::Profit);
    assert_eq!(cell(&profit, "Estimated profit", "amount"), yes("50"));

    // One delivery without a cost makes later figures unknown, not cheaper.
    f.deliver("receipt-0003", "1", None);
    f.sell("sale-000002", "1", "300", Some("300"));
    let profit = f.run(ReportKind::Profit);
    assert_eq!(cell(&profit, "Net sales", "amount"), yes("2,100"));
    assert_eq!(cell(&profit, "Cost of goods sold", "amount"), None);
    assert_eq!(cell(&profit, "Estimated profit", "amount"), None);
    assert!(profit.notes.contains(&"cost_incomplete"));
    // FIFO still knows what the older goods cost.
    settings::set_costing_method(&mut f.w.db, &f.owner, Method::Fifo).unwrap();
    let fifo = f.run(ReportKind::Profit);
    assert_eq!(cell(&fifo, "Cost of goods sold", "amount"), yes("-800"));
    assert_eq!(
        total(&f.run(ReportKind::StockOnHand), "estimatedValue"),
        None
    );
    f.w.assert_ledger_sound();
}

#[test]
fn transfers_carry_their_cost_and_losses_on_the_way_are_counted() {
    let mut f = firm();
    f.deliver("receipt-0001", "10", Some("100"));
    let shop = f.w.location(&f.branch.clone(), "Shop");
    let sent = transfers::dispatch_transfer(
        &mut f.w.db,
        &f.owner,
        "transfer-001",
        &TransferInput {
            from_location_id: f.store.clone(),
            to_location_id: shop,
            reason: None,
            reference: None,
            lines: vec![TransferLineInput {
                product_unit_id: f.piece.clone(),
                quantity: "5".into(),
            }],
            receive_now: false,
        },
    )
    .unwrap();
    // On the way it is in nobody's stock.
    assert_eq!(
        total(&f.run(ReportKind::StockOnHand), "estimatedValue"),
        yes("500")
    );
    transfers::receive_transfer(
        &mut f.w.db,
        &f.owner,
        "arrive-00001",
        &transfers::ReceiptInput {
            transfer_id: sent.id.clone(),
            note: None,
            lines: vec![transfers::ReceiptLineInput {
                transfer_line_id: sent.lines[0].id.clone(),
                received: Some("3".into()),
                damaged: Some("1".into()),
                short: Some("1".into()),
                reason: Some("Leaked".into()),
                in_base_units: true,
            }],
        },
    )
    .unwrap();
    assert_eq!(
        total(&f.run(ReportKind::StockOnHand), "estimatedValue"),
        yes("800")
    );
    assert_eq!(
        cell(&f.run(ReportKind::Profit), "Stock losses", "amount"),
        yes("-200")
    );
    f.w.assert_ledger_sound();
}

#[test]
fn every_report_agrees_with_the_records_behind_it() {
    let mut f = firm();
    f.trade();

    // Purchases: 2,200 charged against 2,000 expected, 220 credited back.
    let bought = f.run(ReportKind::PurchasesBySupplier);
    assert_eq!(
        ["invoiced", "credited", "net", "paid"].map(|c| cell(&bought, "Oil Co", c).unwrap()),
        ["2,200", "220", "1,980", "1,000"]
    );
    let by_product = f.run(ReportKind::PurchasesByProduct);
    assert_eq!(cell(&by_product, "OIL", "priceDifference"), yes("200"));
    let owed = f.run(ReportKind::SupplierBalances);
    let supplier = suppliers::get_supplier(&f.w.db, &f.owner, &f.supplier).unwrap();
    assert_eq!(total(&owed, "balance"), yes(&supplier.balance));
    assert_eq!(total(&owed, "lateOver60"), yes("980"));

    // Sales, however they are grouped, and the earlier sales report, agree.
    let earlier = insight::sales_report(&f.w.db, &f.owner, &f.today, &f.today).unwrap();
    assert_eq!(earlier.net, "1,500");
    for kind in [
        ReportKind::SalesByProduct,
        ReportKind::SalesByCategory,
        ReportKind::SalesByCustomer,
        ReportKind::SalesBySeller,
        ReportKind::SalesByBranch,
        ReportKind::SalesByDay,
        ReportKind::SalesByMonth,
    ] {
        assert_eq!(total(&f.run(kind), "net"), yes(&earlier.net), "{kind:?}");
    }
    let owing = f.run(ReportKind::CustomerBalances);
    let customer = customers::get_customer(&f.w.db, &f.owner, &f.customer).unwrap();
    assert_eq!(total(&owing, "balance"), yes(&customer.balance));
    assert_eq!(total(&owing, "days0to30"), yes("1,000"));

    let moved = f.run(ReportKind::StockMovements);
    assert_eq!(
        [
            "opening",
            "receivedIn",
            "soldOut",
            "customerReturns",
            "supplierReturns",
            "closing"
        ]
        .map(|c| cell(&moved, "OIL", c).unwrap()),
        ["0", "20", "-6", "1", "-2", "13"]
    );
    assert_eq!(f.w.on_hand(&f.store, &f.product), "13");
    assert_eq!(
        cell(&f.run(ReportKind::Expenses), "Rent", "amount"),
        yes("40")
    );
    let held = f.run(ReportKind::Cash);
    let position = money::cash_position(&f.w.db, &f.owner, &f.today, &f.today).unwrap();
    assert_eq!(total(&held, "closing"), yes(&position.closing));
    assert_eq!(cell(&held, "Cash", "closing"), yes("99,450"));
    let people = f.run(ReportKind::StaffActivity);
    assert_eq!(cell(&people, "Test Owner", "salesCompleted"), yes("1"));
    f.w.assert_ledger_sound();
}

#[test]
fn reports_stay_inside_the_users_permissions_and_branches() {
    let mut f = firm();
    f.deliver("receipt-0001", "10", Some("100"));
    f.sell("sale-000001", "2", "600", Some("600"));
    let two = locations::create_branch(&mut f.w.db, &f.owner, "TWO", "Second")
        .unwrap()
        .id;
    let away = f.w.staff("asha", "Store Manager", Some(&two));
    let here = f.w.staff("mary", "Store Manager", Some(&f.branch.clone()));
    let clerk = f.w.staff("juma", "Inventory Clerk", None);
    let run = |actor: &Actor, kind, branch: Option<&str>| {
        reports::run_report(
            &f.w.db,
            actor,
            &ReportRequest {
                branch_id: branch.map(str::to_owned),
                ..f.request(kind)
            },
        )
    };
    let theirs = run(&away, ReportKind::SalesByProduct, None).unwrap();
    assert!(theirs.rows.is_empty());
    assert_eq!(theirs.branches, ["Second"]);
    refused!(
        run(&away, ReportKind::SalesByProduct, Some(&f.branch)),
        OpsError::Denied { .. }
    );
    let ours = run(&here, ReportKind::Profit, None).unwrap();
    assert_eq!(cell(&ours, "Estimated profit", "amount"), yes("400"));
    refused!(
        run(&clerk, ReportKind::Profit, None),
        OpsError::Denied { .. }
    );
    // A clerk sees quantities without values.
    let stock = run(&clerk, ReportKind::StockOnHand, None).unwrap();
    assert!(!stock.columns.iter().any(|c| c.key == "estimatedValue"));
    assert_eq!(
        choices(&f, &clerk),
        [
            ReportKind::StockOnHand,
            ReportKind::StockMovements,
            ReportKind::SupplierBalances
        ]
    );
    assert_eq!(choices(&f, &f.owner), ALL_REPORTS);
    let mut backwards = f.request(ReportKind::Cash);
    backwards.date_from = Some("9999-12-31".into());
    refused!(
        reports::run_report(&f.w.db, &f.owner, &backwards),
        OpsError::Invalid {
            field: "dateTo",
            ..
        }
    );
}

#[test]
fn exports_are_plain_safe_numbers_and_audited() {
    let mut f = firm();
    f.deliver("receipt-0001", "10", Some("100"));
    f.sell("sale-000001", "5", "1500", None);
    let mary = f.w.staff("mary", "Store Manager", None);
    let request = f.request(ReportKind::SalesByCustomer);
    refused!(
        reports::export_report(&mut f.w.db, &mary, &request),
        OpsError::Denied { .. }
    );
    let file = reports::export_report(&mut f.w.db, &f.owner, &request).unwrap();
    assert!(file.file_name.starts_with("sales-by-customer-") && file.file_name.ends_with(".csv"));
    // A customer named like a formula is disarmed; money is a bare number.
    assert!(
        file.content.contains("'=Juma,1,1500,0,1500"),
        "{}",
        file.content
    );
    assert!(file.content.contains("Total,1,1500,0,1500"));
    assert_eq!(f.w.audit_count("report.exported"), 1);
    for kind in ALL_REPORTS {
        let request = f.request(kind);
        let file = reports::export_report(&mut f.w.db, &f.owner, &request).unwrap();
        assert!(file.content.starts_with("\u{feff}Report,"), "{kind:?}");
        // What the screen receives: words, never codes.
        let sent = serde_json::to_value(reports::run_report(&f.w.db, &f.owner, &request).unwrap());
        let notes = sent.unwrap()["notes"].clone();
        for note in notes.as_array().unwrap() {
            assert!(note.as_str().unwrap().ends_with('.'), "{note}");
        }
    }
    f.w.assert_ledger_sound();
}
