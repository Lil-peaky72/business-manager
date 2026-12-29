//! Reports against figures worked out by hand, and against each other.

mod common;

use bm_core::actor::Actor;
use business_manager_operations::customers::{self, CustomerInput};
use business_manager_operations::money::{self, CountInput, RecordInput, RecordType};
use business_manager_operations::payables::{
    self, InvoiceInput, InvoiceLineInput, SupplierPaymentInput, SupplierReturnInput,
    SupplierReturnLineInput,
};
use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::purchasing::{self, Receipt, ReceiptInput, ReceiptLineInput};
use business_manager_operations::reports::{self, ALL_REPORTS, Report, ReportKind, ReportRequest};
use business_manager_operations::returns::{self, Disposition, ReturnInput, ReturnLineInput};
use business_manager_operations::sales::{
    self, PostSaleInput, Sale, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::stock::{self, DocumentInput, DocumentType};
use business_manager_operations::suppliers::{self, SupplierInput};
use business_manager_operations::transfers::{self, TransferInput, TransferLineInput};
use business_manager_operations::{OpsError, context, insight, locations};
use common::*;

struct Firm {
    w: World,
    owner: Actor,
    branch: String,
    store: String,
    product: String,
    piece: String,
    supplier: String,
    customer: String,
    today: String,
}

fn cash() -> Tender {
    Tender {
        method: Method::Cash,
        reference: None,
        account_id: None,
        allow_repeated_reference: false,
    }
}

fn firm() -> Firm {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let (product, piece, _) = w.product("OIL");
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-000001",
        &PriceInput {
            product_unit_id: piece.clone(),
            min_quantity: None,
            unit_price: "300".into(),
            valid_from: today.clone(),
            valid_to: None,
        },
    )
    .unwrap();
    w.fund(&branch, "100000");
    let supplier = suppliers::create_supplier(
        &mut w.db,
        &owner,
        &SupplierInput {
            name: "Oil Co".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let customer = customers::create_customer(
        &mut w.db,
        &owner,
        &CustomerInput {
            name: "=Juma".into(),
            phone: None,
            note: None,
        },
    )
    .unwrap();
    customers::configure_credit(&mut w.db, &owner, &customer.id, 1, true, None).unwrap();
    Firm {
        w,
        owner,
        branch,
        store,
        product,
        piece,
        supplier,
        customer: customer.id,
        today,
    }
}

impl Firm {
    fn deliver(&mut self, request: &str, quantity: &str, cost: Option<&str>) -> Receipt {
        purchasing::receive_goods(
            &mut self.w.db,
            &self.owner,
            request,
            &ReceiptInput {
                order_id: None,
                supplier_id: Some(self.supplier.clone()),
                location_id: Some(self.store.clone()),
                supplier_reference: None,
                note: None,
                lines: vec![ReceiptLineInput {
                    order_line_id: None,
                    product_unit_id: Some(self.piece.clone()),
                    quantity: quantity.into(),
                    damaged: None,
                    unit_cost: cost.map(str::to_owned),
                    difference_note: None,
                }],
            },
        )
        .unwrap()
    }

    fn sell(&mut self, request: &str, quantity: &str, total: &str, paid: Option<&str>) -> Sale {
        sales::post_sale(
            &mut self.w.db,
            &self.owner,
            request,
            &PostSaleInput {
                draft: None,
                sale: Some(SaleInput {
                    location_id: self.store.clone(),
                    customer_id: Some(self.customer.clone()),
                    note: None,
                    lines: vec![SaleLineInput {
                        product_unit_id: self.piece.clone(),
                        quantity: quantity.into(),
                        unit_price: None,
                        discount: None,
                    }],
                }),
                expected_total: total.into(),
                use_credit: None,
                payment: paid.map(|amount| SalePayment {
                    amount: amount.into(),
                    tender: cash(),
                }),
            },
        )
        .unwrap()
    }

    fn give_back(&mut self, request: &str, sale: &Sale, quantity: &str) {
        returns::post_return(
            &mut self.w.db,
            &self.owner,
            request,
            &ReturnInput {
                sale_id: sale.summary.id.clone(),
                reason: "Extra".into(),
                lines: vec![ReturnLineInput {
                    sale_line_id: sale.lines[0].id.clone(),
                    quantity: quantity.into(),
                    in_base_units: false,
                    disposition: Disposition::Restock,
                    note: None,
                }],
                refund: None,
            },
        )
        .unwrap();
    }

    fn adjust(&mut self, request: &str, quantity: &str, direction: &str) {
        stock::create_document(
            &mut self.w.db,
            &self.owner,
            request,
            &DocumentInput {
                post_now: true,
                ..document(
                    DocumentType::Adjustment,
                    &self.store,
                    vec![adjust(&self.piece, quantity, direction)],
                )
            },
        )
        .unwrap();
    }

    fn expense(&mut self, request: &str, amount: &str) {
        let category = money::list_expense_categories(&self.w.db, &self.owner).unwrap();
        let category = match category.first() {
            Some(c) => c.id.clone(),
            None => money::save_expense_category(&mut self.w.db, &self.owner, None, "Rent", true)
                .unwrap()[0]
                .id
                .clone(),
        };
        let account_id = self.w.account(&self.branch, "cash");
        money::create_record(
            &mut self.w.db,
            &self.owner,
            request,
            &RecordInput {
                doc_type: RecordType::Expense,
                account_id,
                to_account_id: None,
                category_id: Some(category),
                amount: amount.into(),
                payee: None,
                reference: None,
                note: None,
                post_now: true,
            },
        )
        .unwrap();
    }

    fn request(&self, kind: ReportKind) -> ReportRequest {
        ReportRequest {
            kind,
            date_from: Some(self.today.clone()),
            date_to: Some(self.today.clone()),
            branch_id: None,
        }
    }

    fn run(&self, kind: ReportKind) -> Report {
        reports::run_report(&self.w.db, &self.owner, &self.request(kind)).unwrap()
    }
}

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
    assert_eq!(line("sold"), yes("2,400"));
    assert_eq!(line("netSales"), yes("1,800"));
    assert_eq!(line("costOfGoods"), yes("-900"));
    assert_eq!(line("grossProfit"), yes("900"));
    assert_eq!(line("stockLosses"), yes("-600"));
    assert_eq!(line("expenses"), yes("-250"));
    assert_eq!(line("result"), yes("50"));
    assert!(profit.notes.contains(&"estimated_average_cost"));
    // Bought 3,000 less 900 sold less 600 lost leaves 1,500 on the shelf.
    let stock = f.run(ReportKind::StockOnHand);
    assert_eq!(cell(&stock, "OIL", "onHand"), yes("10"));
    assert_eq!(total(&stock, "estimatedValue"), yes("1,500"));

    // One delivery without a cost makes later figures unknown, not cheaper.
    f.deliver("receipt-0003", "1", None);
    f.sell("sale-000002", "1", "300", Some("300"));
    let profit = f.run(ReportKind::Profit);
    assert_eq!(cell(&profit, "netSales", "amount"), yes("2,100"));
    assert_eq!(cell(&profit, "costOfGoods", "amount"), None);
    assert_eq!(cell(&profit, "result", "amount"), None);
    assert!(profit.notes.contains(&"cost_incomplete"));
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
        cell(&f.run(ReportKind::Profit), "stockLosses", "amount"),
        yes("-200")
    );
    f.w.assert_ledger_sound();
}

#[test]
fn every_report_agrees_with_the_records_behind_it() {
    let mut f = firm();
    let receipt = f.deliver("receipt-0001", "20", Some("100"));
    let invoice = |amount: &str, quantity: &str| InvoiceInput {
        supplier_id: f.supplier.clone(),
        branch_id: f.branch.clone(),
        supplier_reference: None,
        invoice_date: "2026-01-01".into(),
        due_date: Some("2026-01-31".into()),
        note: None,
        total: amount.into(),
        lines: vec![InvoiceLineInput {
            receipt_line_id: Some(receipt.lines[0].id.clone()),
            quantity: Some(quantity.into()),
            in_base_units: false,
            description: None,
            amount: amount.into(),
        }],
        allow_repeated_reference: false,
    };
    let bill = invoice("2200", "20");
    payables::record_invoice(&mut f.w.db, &f.owner, "invoice-0001", &bill).unwrap();
    payables::pay_supplier(
        &mut f.w.db,
        &f.owner,
        "payment-0001",
        &SupplierPaymentInput {
            supplier_id: f.supplier.clone(),
            branch_id: f.branch.clone(),
            amount: "1000".into(),
            tender: cash(),
            note: None,
            allocations: None,
        },
    )
    .unwrap();
    payables::return_to_supplier(
        &mut f.w.db,
        &f.owner,
        "sendback-001",
        &SupplierReturnInput {
            receipt_id: receipt.id.clone(),
            reason: "Bad seal".into(),
            lines: vec![SupplierReturnLineInput {
                receipt_line_id: receipt.lines[0].id.clone(),
                quantity: "2".into(),
                in_base_units: false,
            }],
        },
    )
    .unwrap();
    let sale = f.sell("sale-000001", "6", "1800", Some("500"));
    f.give_back("return-00001", &sale, "1");
    f.expense("expense-0001", "40");
    let account = f.w.account(&f.branch, "cash");
    money::submit_count(
        &mut f.w.db,
        &f.owner,
        "count-000001",
        &CountInput {
            account_id: account,
            counted: "99450".into(),
            reason: Some("Lost note".into()),
            close_shift: false,
            accept_now: true,
        },
    )
    .unwrap();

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
    assert_eq!(cell(&ours, "result", "amount"), yes("400"));
    refused!(
        run(&clerk, ReportKind::Profit, None),
        OpsError::Denied { .. }
    );
    // A clerk sees quantities without values.
    let stock = run(&clerk, ReportKind::StockOnHand, None).unwrap();
    assert!(!stock.columns.iter().any(|c| c.key == "estimatedValue"));
    assert_eq!(
        reports::available_reports(&f.w.db, &clerk).unwrap(),
        [
            ReportKind::StockOnHand,
            ReportKind::StockMovements,
            ReportKind::SupplierBalances
        ]
    );
    let everything = reports::available_reports(&f.w.db, &f.owner).unwrap();
    assert_eq!(everything, ALL_REPORTS);
    let mut backwards = f.request(ReportKind::Cash);
    backwards.date_from = Some("2027-01-01".into());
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
        reports::export_report(&mut f.w.db, &f.owner, &request).unwrap();
    }
    f.w.assert_ledger_sound();
}
