//! Dashboard, health, notifications, search, reports and the business profile.

mod common;

use business_manager_operations::catalog;
use business_manager_operations::customers::{self, CustomerInput};
use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::returns::{self, Disposition, ReturnInput, ReturnLineInput};
use business_manager_operations::sales::{
    self, PostSaleInput, Sale, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::settings::{self, BusinessDetailsInput};
use business_manager_operations::stock::{self, DocumentType};
use business_manager_operations::{OpsError, context, insight};
use common::*;

fn details(name: &str, email: &str) -> BusinessDetailsInput {
    BusinessDetailsInput {
        name: name.into(),
        time_zone: "Africa/Dar_es_Salaam".into(),
        locale: "en-TZ".into(),
        tax_number: Some("123-456-789".into()),
        address: Some("Dar es Salaam, TZ".into()),
        phone: Some("+255 712 345 678".into()),
        email: Some(email.into()),
    }
}

/// One product at 1,000 a piece with 100 in stock, and a sale of some of it.
fn trading() -> (World, String, String, String) {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, piece, _) = w.product("SODA");
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-000001",
        &PriceInput {
            product_unit_id: piece.clone(),
            min_quantity: None,
            unit_price: "1000".into(),
            valid_from: today,
            valid_to: None,
        },
    )
    .unwrap();
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&piece, "100")]),
    )
    .unwrap();
    (w, product, piece, store)
}

fn sell(
    w: &mut World,
    request: &str,
    store: &str,
    piece: &str,
    quantity: &str,
    total: &str,
) -> Sale {
    let owner = w.owner.clone();
    sales::post_sale(
        &mut w.db,
        &owner,
        request,
        &PostSaleInput {
            draft: None,
            sale: Some(SaleInput {
                location_id: store.into(),
                customer_id: None,
                note: None,
                lines: vec![SaleLineInput {
                    product_unit_id: piece.into(),
                    quantity: quantity.into(),
                    unit_price: None,
                    discount: None,
                }],
            }),
            expected_total: total.into(),
            use_credit: None,
            payment: Some(SalePayment {
                amount: total.into(),
                tender: Tender {
                    method: Method::Cash,
                    reference: None,
                    account_id: None,
                    allow_repeated_reference: false,
                },
            }),
        },
    )
    .unwrap()
}

#[test]
fn an_empty_business_shows_zeroes_and_no_invented_changes() {
    let w = world();
    let d = insight::dashboard(&w.db, &w.owner).unwrap();
    let sales = d.sales_this_month.unwrap();
    assert_eq!(
        (sales.value.as_str(), sales.change_percent, sales.trend),
        ("0", None, vec![0; 30])
    );
    assert_eq!(d.products_in_stock.unwrap().value, "0");
    assert_eq!(
        (
            d.team.unwrap().value.as_str(),
            d.roles.len(),
            d.roles[0].role.as_str()
        ),
        ("1", 1, "Owner")
    );
    assert_eq!((d.staff_roles, d.staff_roles_with_permissions), (4, 4));
    assert!(insight::alerts(&w.db, &w.owner).unwrap().is_empty());
}

#[test]
fn dashboard_and_report_follow_sales_returns_and_payments() {
    let (mut w, _, piece, store) = trading();
    let owner = w.owner.clone();
    let sale = sell(&mut w, "sale-000001", &store, &piece, "10", "10000");
    returns::post_return(
        &mut w.db,
        &owner,
        "return-00001",
        &ReturnInput {
            sale_id: sale.summary.id.clone(),
            reason: "Too many".into(),
            lines: vec![ReturnLineInput {
                sale_line_id: sale.lines[0].id.clone(),
                quantity: "2".into(),
                in_base_units: false,
                disposition: Disposition::Restock,
                note: None,
            }],
            refund: Some(Tender {
                method: Method::Cash,
                reference: None,
                account_id: None,
                allow_repeated_reference: false,
            }),
        },
    )
    .unwrap();
    // Move an earlier sale into the same days of last month to compare with.
    let old = sell(&mut w, "sale-000002", &store, &piece, "4", "4000");
    w.db.transaction(|tx| {
        tx.execute_batch("DROP TRIGGER sale_closed_immutable;")?;
        tx.execute("UPDATE sale SET business_date=date(business_date,'start of month','-1 month') WHERE id=?1", [&old.summary.id])
    })
    .unwrap();

    let d = insight::dashboard(&w.db, &owner).unwrap();
    let figure = d.sales_this_month.unwrap();
    assert_eq!(
        (figure.value.as_str(), figure.change_percent.as_deref()),
        ("8,000", Some("100"))
    );
    assert_eq!(figure.trend.last(), Some(&800_000));
    let products = d.products_in_stock.unwrap();
    assert_eq!(
        (
            products.value.as_str(),
            products.trend[0],
            products.trend[29]
        ),
        ("1", 0, 1)
    );

    let report = insight::sales_report(&w.db, &owner, &d.today, &d.today).unwrap();
    assert_eq!(
        (
            report.sales,
            report.sold.as_str(),
            report.returned.as_str(),
            report.net.as_str()
        ),
        (1, "10,000", "2,000", "8,000")
    );
    assert_eq!(
        (
            report.received.as_str(),
            report.refunded.as_str(),
            report.still_owed.as_str()
        ),
        ("14,000", "2,000", "0")
    );
    assert_eq!(
        (
            report.products[0].net.as_str(),
            report.days.len(),
            report.methods[0].method.as_str()
        ),
        ("8,000", 1, "cash")
    );
    assert!(matches!(
        insight::sales_report(&w.db, &owner, "2026-02-02", "2026-02-01"),
        Err(OpsError::Invalid {
            field: "dateTo",
            ..
        })
    ));
}

#[test]
fn health_reports_what_is_really_wrong() {
    let (mut w, _, piece, store) = trading();
    sell(&mut w, "sale-000001", &store, &piece, "1", "1000");
    let health = insight::system_health(&w.db, &w.owner).unwrap();
    assert_eq!((health.percent.as_str(), health.checks.len()), ("100", 7));
    w.db.transaction(|tx| tx.execute("UPDATE stock_balance SET on_hand_base=1", []))
        .unwrap();
    let health = insight::system_health(&w.db, &w.owner).unwrap();
    let failed: Vec<_> = health
        .checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| c.code.clone())
        .collect();
    assert_eq!(
        (health.percent.as_str(), failed),
        ("85", vec!["stock_ledger".to_owned()])
    );
    // Someone edits history behind the app's back.
    w.db.transaction(|tx| {
        tx.execute_batch("DROP TRIGGER audit_log_no_update;")?;
        tx.execute("UPDATE audit_log SET reason='changed' WHERE rowid=1", [])
    })
    .unwrap();
    assert_eq!(
        insight::system_health(&w.db, &w.owner).unwrap().percent,
        "71"
    );
}

#[test]
fn notifications_and_search_respect_permissions() {
    let (mut w, product, piece, store) = trading();
    let owner = w.owner.clone();
    let clerk = w.staff("clerk", "Inventory Clerk", None);
    let cashier = w.staff("cashier", "Cashier", None);
    customers::create_customer(
        &mut w.db,
        &owner,
        &CustomerInput {
            name: "Sodalite Shop".into(),
            phone: None,
            note: None,
        },
    )
    .unwrap();
    stock::create_document(
        &mut w.db,
        &clerk,
        "adjust-0001",
        &document(
            DocumentType::Adjustment,
            &store,
            vec![adjust(&piece, "1", "decrease")],
        ),
    )
    .unwrap();
    let kinds = |who| {
        insight::alerts(&w.db, who)
            .unwrap()
            .into_iter()
            .map(|a| (a.kind, a.count))
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&owner), [("stock_approvals", 1)]);
    assert!(kinds(&clerk).is_empty());
    let sale = sell(&mut w, "sale-000001", &store, &piece, "100", "100000");
    assert!(
        insight::alerts(&w.db, &owner)
            .unwrap()
            .iter()
            .any(|a| a.kind == "out_of_stock" && a.count == 1)
    );

    let found = |who, query: &str| {
        insight::search(&w.db, who, query)
            .unwrap()
            .into_iter()
            .map(|h| (h.kind, h.id))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        found(&owner, "SODA")
            .iter()
            .map(|h| h.0)
            .collect::<Vec<_>>(),
        ["product", "customer"]
    );
    assert_eq!(found(&owner, "sal-0"), [("sale", sale.summary.id.clone())]);
    assert_eq!(found(&clerk, "soda"), [("product", product)]);
    assert!(found(&owner, "s").is_empty() && found(&owner, "%%").is_empty());

    let d = insight::dashboard(&w.db, &cashier).unwrap();
    assert!(
        d.sales_this_month.is_some()
            && d.products_in_stock.is_none()
            && d.team.is_none()
            && d.roles.is_empty()
    );
    let d = insight::dashboard(&w.db, &clerk).unwrap();
    assert!(d.sales_this_month.is_none() && d.products_in_stock.is_some());
    assert!(matches!(
        insight::sales_report(&w.db, &clerk, "2026-01-01", "2026-01-02"),
        Err(OpsError::Denied { .. })
    ));
}

#[test]
fn only_the_owner_edits_the_business_profile_and_it_is_audited() {
    let mut w = world();
    let owner = w.owner.clone();
    let manager = w.staff("manager", "Store Manager", None);
    assert_eq!(
        settings::business_details(&w.db, &manager).unwrap().name,
        "Test Traders"
    );
    let saved = settings::update_business_details(
        &mut w.db,
        &owner,
        &details("Tanzania Traders Ltd", "info@example.co.tz"),
    )
    .unwrap();
    assert_eq!(
        (saved.tax_number.as_str(), saved.address.as_str()),
        ("123-456-789", "Dar es Salaam, TZ")
    );
    assert!(matches!(
        settings::update_business_details(&mut w.db, &manager, &details("Mine", "a@b.c")),
        Err(OpsError::Denied { .. })
    ));
    for bad in ["nope", "@x.y", "a b@c.d", "a@b"] {
        assert!(matches!(
            settings::update_business_details(&mut w.db, &owner, &details("X", bad)),
            Err(OpsError::Invalid { field: "email", .. })
        ));
    }
    assert_eq!(w.audit_count("business.updated"), 1);
    w.assert_ledger_sound();
}

#[test]
fn a_product_at_its_reorder_level_is_listed_until_enough_is_there() {
    let (mut w, product, piece, store) = trading();
    let owner = w.owner.clone();
    let level = |w: &mut World, level: Option<&str>| {
        let now = catalog::get_product(&w.db, &owner, &product)
            .unwrap()
            .product;
        let input = catalog::ProductInput {
            sku: now.sku,
            name: now.name,
            description: None,
            category_id: None,
            base_unit_id: now.base_unit_id,
            qty_scale: now.qty_scale,
            reorder_level: level.map(str::to_owned),
            barcode: None,
        };
        catalog::update_product(&mut w.db, &owner, &product, now.version, &input)
    };
    let low = |w: &World| {
        let kinds = insight::alerts(&w.db, &owner).unwrap();
        let alert = kinds.iter().any(|a| a.kind == "low_stock" && a.count == 1);
        (stock::low_stock(&w.db, &owner).unwrap(), alert)
    };
    assert_eq!(low(&w), (vec![], false));
    refused!(
        level(&mut w, Some("2.5")),
        OpsError::Invalid {
            field: "reorderLevel",
            ..
        }
    );
    let saved = level(&mut w, Some("20")).unwrap();
    assert_eq!(saved.product.reorder_level.as_deref(), Some("20"));
    assert_eq!(low(&w), (vec![], false));
    sell(&mut w, "sale-000001", &store, &piece, "80", "80000");
    let (rows, alert) = low(&w);
    assert!(alert);
    assert_eq!(
        (rows[0].on_hand.as_str(), rows[0].on_order.as_str()),
        ("20", "0")
    );
    // Nothing left is still on the list, and counts as out of stock in the bell.
    sell(&mut w, "sale-000002", &store, &piece, "20", "20000");
    let (rows, alert) = low(&w);
    assert_eq!((rows.len(), alert), (1, false));
    level(&mut w, None).unwrap();
    assert_eq!(low(&w), (vec![], false));
    // The owner is told to back up once there are sales to lose.
    let alerts = insight::alerts(&w.db, &owner).unwrap();
    assert!(alerts.iter().any(|a| a.kind == "no_backup"));
}
