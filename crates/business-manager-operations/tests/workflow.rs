//! The Milestone 5 demonstration, end to end on the encrypted database.

mod common;

use business_manager_db::Database;
use business_manager_operations::audit::{self, AuditFilter};
use business_manager_operations::catalog::{self, ProductInput, ProductUnitInput, UnitInput};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::stock::{self, BalanceFilter, DocumentType, MovementFilter};
use business_manager_operations::transfers::{self, TransferInput, TransferLineInput};
use business_manager_operations::{OpsError, context};
use common::*;

#[test]
fn twelve_step_workflow_persists_across_restart() {
    let mut w = world();
    let owner = w.owner.clone();

    // 1-3. Category, product, units and conversion.
    let drinks = w.category("Drinks", None);
    let soda = w.category("Soda", Some(&drinks));
    let piece = catalog::create_unit(
        &mut w.db,
        &owner,
        &UnitInput {
            name: "Bottle".into(),
            symbol: "btl".into(),
        },
    )
    .unwrap();
    let crate_unit = catalog::create_unit(
        &mut w.db,
        &owner,
        &UnitInput {
            name: "Crate".into(),
            symbol: "crt".into(),
        },
    )
    .unwrap();
    let product = catalog::create_product(
        &mut w.db,
        &owner,
        &ProductInput {
            sku: "SODA-350".into(),
            name: "Soda 350 ml".into(),
            description: Some("Returnable bottle".into()),
            category_id: Some(soda.clone()),
            base_unit_id: piece.id.clone(),
            qty_scale: 0,
            reorder_level: None,
            barcode: None,
        },
    )
    .unwrap();
    let id = product.product.id.clone();
    let detail = catalog::add_product_unit(
        &mut w.db,
        &owner,
        &id,
        &ProductUnitInput {
            unit_id: crate_unit.id.clone(),
            factor_num: 24,
            factor_den: 1,
            for_sale: true,
            for_purchase: true,
            barcode: None,
        },
    )
    .unwrap();
    let base = detail.units.iter().find(|u| u.is_base).unwrap().id.clone();
    let carton = detail.units.iter().find(|u| !u.is_base).unwrap().id.clone();

    // 4. Wholesale pricing with a quantity break.
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    let price = |min: Option<&str>, amount: &str| PriceInput {
        product_unit_id: carton.clone(),
        min_quantity: min.map(str::to_owned),
        unit_price: amount.into(),
        valid_from: today.clone(),
        valid_to: None,
    };
    pricing::set_price(&mut w.db, &owner, "price-default-1", &price(None, "14000")).unwrap();
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-break-0001",
        &price(Some("10"), "13,500"),
    )
    .unwrap();
    let one = pricing::applicable_price(&w.db, &owner, &carton, "3", None)
        .unwrap()
        .unwrap();
    assert_eq!(one.unit_price, "14,000");
    let ten = pricing::applicable_price(&w.db, &owner, &carton, "10", None)
        .unwrap()
        .unwrap();
    assert_eq!(ten.unit_price, "13,500");
    assert!(
        pricing::applicable_price(&w.db, &owner, &base, "1", None)
            .unwrap()
            .is_none()
    );

    // 5. Two locations.
    let branch = w.main_branch();
    let store = w.location(&branch, "Main warehouse");
    let shop = w.location(&branch, "Shop floor");

    // 6-7. Opening stock then a receipt, in different units.
    let opening = stock::create_document(
        &mut w.db,
        &owner,
        "open-000001",
        &document(DocumentType::Opening, &store, vec![line(&carton, "10")]),
    )
    .unwrap();
    assert_eq!(
        (opening.status.as_str(), opening.number.as_str()),
        ("posted", "MAIN-OPN-000001")
    );
    let mut receipt = document(
        DocumentType::Receipt,
        &store,
        vec![line(&carton, "5"), line(&base, "6")],
    );
    receipt.supplier_name = Some("Coast Bottlers".into());
    stock::create_document(&mut w.db, &owner, "recv-000001", &receipt).unwrap();

    // 8. Balances.
    assert_eq!(w.on_hand(&store, &id), "366");
    let balances = stock::list_balances(&w.db, &owner, &BalanceFilter::default()).unwrap();
    assert_eq!(
        balances.items[0].equivalent.as_deref(),
        Some("15 crt + 6 btl")
    );

    // 9. Transfer: dispatch, then receive with a shortage.
    let dispatched = transfers::dispatch_transfer(
        &mut w.db,
        &owner,
        "trf-0000001",
        &TransferInput {
            from_location_id: store.clone(),
            to_location_id: shop.clone(),
            reason: None,
            reference: None,
            lines: vec![TransferLineInput {
                product_unit_id: carton.clone(),
                quantity: "3".into(),
            }],
            receive_now: false,
        },
    )
    .unwrap();
    assert_eq!(dispatched.status, "in_transit");
    assert_eq!(w.on_hand(&store, &id), "294");
    assert_eq!(w.on_hand(&shop, &id), "0");
    let line_id = dispatched.lines[0].id.clone();
    let received = transfers::receive_transfer(
        &mut w.db,
        &owner,
        "rcpt-000001",
        &transfers::ReceiptInput {
            transfer_id: dispatched.id.clone(),
            note: None,
            lines: vec![transfers::ReceiptLineInput {
                transfer_line_id: line_id,
                received: Some("70".into()),
                damaged: Some("1".into()),
                short: Some("1".into()),
                reason: Some("One broken, one missing".into()),
                in_base_units: true,
            }],
        },
    )
    .unwrap();
    assert_eq!(received.status, "completed");
    assert!(received.has_discrepancy);
    assert_eq!(w.on_hand(&shop, &id), "70");

    // 10. History.
    let movements = stock::list_movements(
        &w.db,
        &owner,
        &MovementFilter {
            product_id: Some(id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let kinds: Vec<&str> = movements
        .items
        .iter()
        .rev()
        .map(|m| m.movement_type.as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "opening",
            "receipt",
            "receipt",
            "transfer_out",
            "transfer_in"
        ]
    );

    // 11. Audit.
    for action in [
        "category.created",
        "product.created",
        "product_unit.added",
        "price.created",
        "location.created",
        "stock.opening_posted",
        "stock.receipt_posted",
        "transfer.dispatched",
        "transfer.received",
    ] {
        assert!(w.audit_count(action) >= 1, "missing audit event {action}");
    }
    let page = audit::search(
        &w.db,
        &owner,
        &AuditFilter {
            category: Some("stock".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.events.len(), 2);
    assert_eq!(page.events[0].actor_name, "Test Owner");
    assert_eq!(page.events[0].entity_label, "MAIN-RCV-000001");

    // 12. A seller cannot do restricted things.
    let seller = w.staff("seller", "Seller", None);
    let denied = stock::create_document(
        &mut w.db,
        &seller,
        "open-000002",
        &document(DocumentType::Receipt, &store, vec![line(&base, "1")]),
    );
    assert!(matches!(denied, Err(OpsError::Denied { .. })));
    assert_eq!(w.audit_count("access.denied"), 1);
    w.assert_ledger_sound();

    // Everything is still there after a restart.
    let file = path(&w.dir);
    drop(w.db);
    let reopened = Database::open(&file, &KEY).unwrap();
    let again = catalog::get_product(&reopened, &owner, &id).unwrap();
    assert_eq!(again.units.len(), 2);
    assert!(again.base_locked);
    let balances = stock::list_balances(
        &reopened,
        &owner,
        &BalanceFilter {
            by_product: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(balances.items[0].on_hand, "364");
    assert!(
        Database::open(&file, &[0_u8; 32]).is_err(),
        "the file must stay encrypted"
    );
}
