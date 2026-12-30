//! Debts from before the business used the program, and lists brought in from a
//! file, on the encrypted database.

mod common;

use business_manager_operations::customers::{self, CustomerInput, OpeningInput};
use business_manager_operations::import::{self, ImportKind, ImportOptions, ImportResult, Rows};
use business_manager_operations::payables::{
    self, InvoiceShare, SupplierOpeningInput, SupplierPaymentInput,
};
use business_manager_operations::payments::{
    self, AllocationInput, ApplyCreditInput, Method, PaymentInput, Tender,
};
use business_manager_operations::reports::{self, ReportKind, ReportRequest};
use business_manager_operations::returns::{self, Disposition, ReturnInput, ReturnLineInput};
use business_manager_operations::sales::{self, PostSaleInput, SaleInput, SaleLineInput};
use business_manager_operations::stock::{self, DocumentType};
use business_manager_operations::suppliers::{self, SupplierInput};
use business_manager_operations::{OpsError, audit, catalog, context, insight, pricing};
use common::*;

fn cash() -> Tender {
    Tender {
        method: Method::Cash,
        reference: None,
        account_id: None,
        allow_repeated_reference: false,
    }
}

fn customer(w: &mut World, name: &str) -> String {
    let owner = w.owner.clone();
    customers::create_customer(
        &mut w.db,
        &owner,
        &CustomerInput {
            name: name.into(),
            phone: None,
            note: None,
        },
    )
    .unwrap()
    .id
}

fn owes(w: &World, id: &str) -> (String, String) {
    let c = customers::get_customer(&w.db, &w.owner, id).unwrap();
    (c.owed, c.credit)
}

fn report(w: &World, kind: ReportKind) -> Vec<Vec<Option<String>>> {
    let today = context::my_permissions(&w.db, &w.owner).unwrap().today;
    let dates = (!kind.is_as_at_now()).then_some(today);
    let request = ReportRequest {
        kind,
        date_from: dates.as_ref().map(|_| "2020-01-01".to_owned()),
        date_to: dates,
        branch_id: None,
    };
    let report = reports::run_report(&w.db, &w.owner, &request).unwrap();
    serde_json::from_value(
        serde_json::to_value(report.rows.iter().map(|r| &r.cells).collect::<Vec<_>>()).unwrap(),
    )
    .unwrap()
}

#[test]
fn an_opening_debt_is_owed_paid_and_never_counted_as_sold() {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let asha = customer(&mut w, "Asha");
    let debt = OpeningInput {
        customer_id: asha.clone(),
        branch_id: branch.clone(),
        amount: "120,000".into(),
        owed_since: "2020-03-01".into(),
        note: Some("From the old book".into()),
    };
    let made = customers::record_opening(&mut w.db, &owner, "opening-0001", &debt).unwrap();
    assert_eq!(
        (
            made.number.as_str(),
            made.outstanding.as_str(),
            made.can_remove
        ),
        ("MAIN-OWE-000001", "120,000", true)
    );
    // The same form sent twice is one debt.
    let again = customers::record_opening(&mut w.db, &owner, "opening-0001", &debt).unwrap();
    assert_eq!(again.id, made.id);
    assert_eq!(owes(&w, &asha), ("120,000".into(), "0".into()));

    for (field, bad) in [
        (
            "amount",
            OpeningInput {
                amount: "0".into(),
                ..debt.clone()
            },
        ),
        (
            "owedSince",
            OpeningInput {
                owed_since: "2999-01-01".into(),
                ..debt.clone()
            },
        ),
        (
            "owedSince",
            OpeningInput {
                owed_since: "1 March".into(),
                ..debt.clone()
            },
        ),
    ] {
        let refused = customers::record_opening(&mut w.db, &owner, "opening-0002", &bad);
        assert!(matches!(refused, Err(OpsError::Invalid { field: f, .. }) if f == field));
    }

    // It is old debt in the report of balances, and nothing was sold.
    let balances = report(&w, ReportKind::CustomerBalances);
    assert_eq!(balances[0][5].as_deref(), Some("120,000"), "{balances:?}");
    assert!(report(&w, ReportKind::SalesByCustomer).is_empty());
    let sold = insight::dashboard(&w.db, &owner)
        .unwrap()
        .sales_this_month
        .unwrap();
    assert_eq!(sold.value, "0");

    // Paid in part, then too much, then reversed, then removed.
    let pay = |amount: &str, chosen: Option<Vec<AllocationInput>>| PaymentInput {
        customer_id: asha.clone(),
        branch_id: branch.clone(),
        amount: amount.into(),
        tender: cash(),
        note: None,
        allocations: chosen,
    };
    let paid =
        payments::record_payment(&mut w.db, &owner, "payment-0001", &pay("50000", None)).unwrap();
    assert_eq!(
        (
            paid.allocations[0].kind.as_str(),
            paid.allocations[0].sale_number.as_str()
        ),
        ("opening", "MAIN-OWE-000001")
    );
    assert_eq!(owes(&w, &asha).0, "70,000");
    refused!(
        payments::record_payment(&mut w.db, &owner, "payment-0002", &pay("70001", None)),
        OpsError::Invalid { .. }
    );
    let chosen = vec![AllocationInput {
        sale_id: made.id.clone(),
        amount: "70000".into(),
    }];
    payments::record_payment(
        &mut w.db,
        &owner,
        "payment-0003",
        &pay("70000", Some(chosen)),
    )
    .unwrap();
    assert_eq!(owes(&w, &asha).0, "0");
    w.assert_ledger_sound();
    refused!(
        customers::remove_opening(&mut w.db, &owner, &made.id, "Wrong"),
        OpsError::Conflict(_)
    );
    let statement = customers::customer_statement(&w.db, &owner, &asha, None, None).unwrap();
    let kinds: Vec<_> = statement.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["opening", "payment", "payment"]);
    assert_eq!(statement.closing_balance, "0");

    payments::reverse_payment(&mut w.db, &owner, &paid.id, "Typed twice").unwrap();
    assert_eq!(owes(&w, &asha).0, "50,000");
    w.assert_ledger_sound();

    // Entered for the wrong person: it can be taken back while nothing was paid.
    let juma = customer(&mut w, "Juma");
    let wrong = customers::record_opening(
        &mut w.db,
        &owner,
        "opening-0003",
        &OpeningInput {
            customer_id: juma.clone(),
            ..debt.clone()
        },
    )
    .unwrap();
    let gone = customers::remove_opening(&mut w.db, &owner, &wrong.id, "Other customer").unwrap();
    assert_eq!(gone.removed_reason.as_deref(), Some("Other customer"));
    refused!(
        customers::remove_opening(&mut w.db, &owner, &wrong.id, "Again"),
        OpsError::Conflict(_)
    );
    assert_eq!(owes(&w, &juma).0, "0");
    let statement = customers::customer_statement(&w.db, &owner, &juma, None, None).unwrap();
    assert_eq!(
        (statement.entries.len(), statement.closing_balance.as_str()),
        (2, "0")
    );
    w.assert_ledger_sound();
}

#[test]
fn an_opening_debt_counts_for_the_credit_limit_and_takes_credit() {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let (_, piece, _) = w.product("SODA");
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-000001",
        &pricing::PriceInput {
            product_unit_id: piece.clone(),
            min_quantity: None,
            unit_price: "1000".into(),
            valid_from: today.clone(),
            valid_to: None,
        },
    )
    .unwrap();
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&piece, "100")]),
    )
    .unwrap();
    let asha = customer(&mut w, "Asha");
    let version = customers::get_customer(&w.db, &owner, &asha)
        .unwrap()
        .version;
    customers::configure_credit(&mut w.db, &owner, &asha, version, true, Some("15000")).unwrap();
    let debt = customers::record_opening(
        &mut w.db,
        &owner,
        "opening-0001",
        &OpeningInput {
            customer_id: asha.clone(),
            branch_id: branch,
            amount: "10000".into(),
            owed_since: today,
            note: None,
        },
    )
    .unwrap();
    let sell = |w: &mut World, request: &str, quantity: &str, total: &str| {
        sales::post_sale(
            &mut w.db,
            &owner,
            request,
            &PostSaleInput {
                draft: None,
                sale: Some(SaleInput {
                    location_id: store.clone(),
                    customer_id: Some(asha.clone()),
                    note: None,
                    lines: vec![SaleLineInput {
                        product_unit_id: piece.clone(),
                        quantity: quantity.into(),
                        unit_price: None,
                        discount: None,
                    }],
                }),
                expected_total: total.into(),
                use_credit: None,
                payment: None,
            },
        )
    };
    refused!(
        sell(&mut w, "sale-000001", "6", "6000"),
        OpsError::Conflict(_)
    );
    let sale = sell(&mut w, "sale-000002", "5", "5000").unwrap();
    // The payment settles the older debt first.
    let owner = w.owner.clone();
    payments::record_payment(
        &mut w.db,
        &owner,
        "payment-0001",
        &PaymentInput {
            customer_id: asha.clone(),
            branch_id: debt.branch_id.clone(),
            amount: "12000".into(),
            tender: cash(),
            note: None,
            allocations: None,
        },
    )
    .map(|p| assert_eq!(p.allocations.len(), 2))
    .unwrap();
    assert_eq!(owes(&w, &asha).0, "3,000");
    // Goods come back: 3,000 settles the sale and the rest is credit, which a
    // second opening debt can take.
    returns::post_return(
        &mut w.db,
        &owner,
        "return-00001",
        &ReturnInput {
            sale_id: sale.summary.id.clone(),
            reason: "Too many".into(),
            lines: vec![ReturnLineInput {
                sale_line_id: sale.lines[0].id.clone(),
                quantity: "4".into(),
                in_base_units: false,
                disposition: Disposition::Restock,
                note: None,
            }],
            refund: None,
        },
    )
    .unwrap();
    assert_eq!(owes(&w, &asha), ("0".into(), "1,000".into()));
    let second = customers::record_opening(
        &mut w.db,
        &owner,
        "opening-0002",
        &OpeningInput {
            customer_id: asha.clone(),
            branch_id: debt.branch_id,
            amount: "2500".into(),
            owed_since: "2026-01-01".into(),
            note: None,
        },
    )
    .unwrap();
    let left = payments::apply_credit(
        &mut w.db,
        &owner,
        "credit-00001",
        &ApplyCreditInput {
            sale_id: second.id,
            amount: "1000".into(),
        },
    )
    .unwrap();
    assert_eq!(left, "1,500");
    assert_eq!(owes(&w, &asha), ("1,500".into(), "0".into()));
    w.assert_ledger_sound();
}

#[test]
fn what_is_owed_to_a_supplier_from_before_is_paid_but_not_bought() {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    w.fund(&branch, "1000000");
    let supplier = suppliers::create_supplier(
        &mut w.db,
        &owner,
        &SupplierInput {
            name: "Kilimo".into(),
            ..SupplierInput::default()
        },
    )
    .unwrap()
    .id;
    let bill = payables::record_supplier_opening(
        &mut w.db,
        &owner,
        "opening-0001",
        &SupplierOpeningInput {
            supplier_id: supplier.clone(),
            branch_id: branch.clone(),
            amount: "900000".into(),
            owed_since: "2026-11-01".into(),
            due_date: Some("2026-12-01".into()),
            note: None,
        },
    )
    .unwrap();
    assert_eq!(
        (bill.number.as_str(), bill.is_opening, bill.payment_state),
        ("MAIN-OWD-000001", true, "unpaid")
    );
    assert!(report(&w, ReportKind::PurchasesBySupplier).is_empty());
    assert_eq!(report(&w, ReportKind::SupplierBalances).len(), 1);
    payables::pay_supplier(
        &mut w.db,
        &owner,
        "payment-0001",
        &SupplierPaymentInput {
            supplier_id: supplier.clone(),
            branch_id: branch,
            amount: "400000".into(),
            tender: cash(),
            note: None,
            allocations: Some(vec![InvoiceShare {
                invoice_id: bill.id,
                amount: "400000".into(),
            }]),
        },
    )
    .unwrap();
    let after = suppliers::get_supplier(&w.db, &owner, &supplier).unwrap();
    assert_eq!(after.owed, "500,000");
    let statement = suppliers::supplier_statement(&w.db, &owner, &supplier, None, None).unwrap();
    let kinds: Vec<_> = statement.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["opening", "payment"]);
    w.assert_ledger_sound();
}

fn sheet(rows: &[&[&str]]) -> Rows {
    rows.iter()
        .enumerate()
        .map(|(i, r)| (i as u32 + 1, r.iter().map(|c| (*c).to_owned()).collect()))
        .collect()
}

fn bring(w: &mut World, options: &ImportOptions, rows: &Rows, commit: bool) -> ImportResult {
    let owner = w.owner.clone();
    import::import(&mut w.db, &owner, options, rows, commit).unwrap()
}

#[test]
fn a_list_of_products_comes_in_whole_or_not_at_all() {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let options = ImportOptions {
        kind: ImportKind::Products,
        location_id: Some(store.clone()),
        branch_id: None,
    };
    let head: &[&str] = &[
        "SKU",
        "Product name",
        "Category",
        "Unit",
        "Price",
        "Barcode",
        "Stock now",
        "Cost",
        "Pack",
        "Units in pack",
        "Pack price",
        "Pack barcode",
        "Shelf",
    ];
    let soda: &[&str] = &[
        "SOD",
        "Soda",
        "Drinks / Cold",
        "Bottle",
        "1,000",
        "600100",
        "48",
        "700",
        "Crate",
        "24",
        "22000",
        "600124",
        "A1",
    ];
    let sugar: &[&str] = &["SUG", "Sugar", "Food", "Kg", "2800.50", "", "12.5", "2500"];
    let wrong = sheet(&[
        head,
        soda,
        &["RICE", "Rice", "Food", "Kg", "12,34"],
        &["", "No code", "", "Kg"],
        &["SOD", "Soda again", "", "Bottle"],
        &["TEA", "Tea", "", "Box", "500", "600100"],
    ]);
    let tried = bring(&mut w, &options, &wrong, true);
    assert!(!tried.done);
    let at: Vec<_> = tried.problems.iter().map(|p| (p.row, p.column)).collect();
    assert_eq!(
        at,
        [
            (3, Some("Selling price")),
            (4, Some("Code")),
            (5, Some("Name")),
            (6, Some("Barcode"))
        ],
        "{:?}",
        tried.problems
    );
    assert_eq!(w.count("SELECT count(*) FROM product"), 0);
    assert_eq!(w.count("SELECT count(*) FROM category"), 0);

    let good = sheet(&[head, soda, sugar]);
    let units = w.count("SELECT count(*) FROM unit");
    let shown = bring(&mut w, &options, &good, false);
    assert!(!shown.done && shown.problems.is_empty());
    assert_eq!(
        (
            shown.added,
            shown.new_categories,
            shown.prices,
            shown.stock_lines
        ),
        (2, 3, 3, 2)
    );
    assert_eq!(shown.ignored_columns, ["Shelf"]);
    assert_eq!(w.count("SELECT count(*) FROM product"), 0);
    assert_eq!(
        w.count("SELECT count(*) FROM audit_log WHERE action LIKE 'product%'"),
        0
    );

    assert!(bring(&mut w, &options, &good, true).done);
    assert_eq!(
        w.count("SELECT count(*) FROM unit"),
        units + shown.new_units as i64
    );
    let all = catalog::product_options(&w.db, &owner).unwrap();
    let soda_now = all.iter().find(|p| p.sku == "SOD").unwrap();
    assert_eq!(soda_now.units.len(), 2);
    assert_eq!(soda_now.units[1].barcode.as_deref(), Some("600124"));
    assert_eq!(w.on_hand(&store, &soda_now.id), "48");
    let sugar_now = all.iter().find(|p| p.sku == "SUG").unwrap();
    assert_eq!(
        (
            sugar_now.qty_scale,
            w.on_hand(&store, &sugar_now.id).as_str()
        ),
        (1, "12.5")
    );
    let value = report(&w, ReportKind::StockOnHand);
    assert!(
        format!("{value:?}").contains("33,600"),
        "48 at 700: {value:?}"
    );
    assert_eq!(w.audit_count("import.completed"), 1);

    // The same file again changes nothing, and finds what is new.
    let more = sheet(&[head, soda, sugar, &["SALT", "Salt", "Food", "Kg", "900"]]);
    let again = bring(&mut w, &options, &more, true);
    assert_eq!(
        (again.added, again.skipped, again.new_categories),
        (1, 2, 0)
    );
    assert_eq!(w.on_hand(&store, &soda_now.id), "48");
    w.assert_ledger_sound();

    // A scan finds the product; the code cannot be given to another one.
    let found = catalog::list_products(
        &w.db,
        &owner,
        &catalog::ProductFilter {
            search: Some("600124".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.items[0].sku, "SOD");
    let sugar_unit = &sugar_now.units[0].id;
    refused!(
        catalog::set_barcode(&mut w.db, &owner, sugar_unit, Some("600100")),
        OpsError::Invalid {
            field: "barcode",
            ..
        }
    );
    refused!(
        catalog::set_barcode(&mut w.db, &owner, sugar_unit, Some("60 01")),
        OpsError::Invalid {
            field: "barcode",
            ..
        }
    );
    catalog::set_barcode(&mut w.db, &owner, sugar_unit, Some("600999")).unwrap();
    catalog::set_barcode(&mut w.db, &owner, sugar_unit, None).unwrap();
}

#[test]
fn customers_and_suppliers_come_in_with_what_is_owed() {
    let mut w = world();
    let branch = w.main_branch();
    let mut options = ImportOptions {
        kind: ImportKind::Customers,
        location_id: None,
        branch_id: None,
    };
    let rows = sheet(&[
        &["Name", "Phone", "Credit limit", "Owes now", "Owed since"],
        &["Asha", "712000111", "500000", "120000", "30/11/2026"],
        &["Juma", "", "", "", ""],
    ]);
    let owner = w.owner.clone();
    refused!(
        import::import(&mut w.db, &owner, &options, &rows, false),
        OpsError::Invalid {
            field: "branchId",
            ..
        }
    );
    options.branch_id = Some(branch);
    let done = bring(&mut w, &options, &rows, true);
    assert_eq!(
        (done.added, done.debts, done.debts_total.as_deref()),
        (2, 1, Some("120,000"))
    );
    let asha = customers::list_customers(&w.db, &owner, &Default::default())
        .unwrap()
        .items;
    assert_eq!(
        (
            asha[0].owed.as_str(),
            asha[0].credit_limit.as_deref(),
            asha[1].credit_allowed
        ),
        ("120,000", Some("500,000"), false)
    );
    assert_eq!(asha[0].phone, "0712000111");
    let since = customers::customer_openings(&w.db, &owner, &asha[0].id).unwrap();
    assert_eq!(since[0].owed_since, "2026-11-30");
    options.kind = ImportKind::Suppliers;
    let rows = sheet(&[
        &["Supplier", "Tel", "Terms", "We owe"],
        &["Kilimo", "0754", "30", "900000"],
    ]);
    assert!(bring(&mut w, &options, &rows, true).done);
    let kilimo = &suppliers::list_suppliers(&w.db, &owner, &Default::default())
        .unwrap()
        .items[0];
    assert_eq!(
        (kilimo.owed.as_str(), kilimo.payment_terms_days),
        ("900,000", Some(30))
    );
    w.assert_ledger_sound();

    // Refused without the names of the columns, and to people who may not.
    refused!(
        import::import(
            &mut w.db,
            &owner,
            &options,
            &sheet(&[&["a", "b"], &["x", "y"]]),
            true
        ),
        OpsError::Invalid { field: "file", .. }
    );
    let cashier = w.staff("cashier", "Cashier", None);
    refused!(
        import::import(&mut w.db, &cashier, &options, &rows, true),
        OpsError::Denied { .. }
    );
    let _ = audit::actors(&w.db, &owner).unwrap();
}
