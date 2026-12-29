//! The refusals: what the services must not allow, and what a refusal leaves behind.

mod common;

use business_manager_operations::audit::{self, AuditFilter};
use business_manager_operations::catalog::{
    self, CategoryInput, ProductFilter, ProductInput, ProductUnitInput,
};
use business_manager_operations::locations::{self, LocationInput};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::stock::{
    self, BalanceFilter, DocumentFilter, DocumentType, MovementFilter,
};
use business_manager_operations::transfers::{
    self, ReceiptInput, ReceiptLineInput, TransferInput, TransferLineInput,
};
use business_manager_operations::{OpsError, context};
use common::*;

fn product_input(d: &catalog::ProductDetail) -> ProductInput {
    ProductInput {
        sku: d.product.sku.clone(),
        name: d.product.name.clone(),
        description: Some(d.product.description.clone()),
        category_id: d.product.category_id.clone(),
        base_unit_id: d.product.base_unit_id.clone(),
        qty_scale: d.product.qty_scale,
    }
}

fn transfer(from: &str, to: &str, unit: &str, quantity: &str) -> TransferInput {
    TransferInput {
        from_location_id: from.into(),
        to_location_id: to.into(),
        reason: None,
        reference: None,
        lines: vec![TransferLineInput {
            product_unit_id: unit.into(),
            quantity: quantity.into(),
        }],
        receive_now: false,
    }
}

macro_rules! refused {
    ($result:expr, $pattern:pat) => {{
        let result = $result;
        assert!(
            matches!(result, Err($pattern)),
            "expected {}, got {:?}",
            stringify!($pattern),
            result.err()
        );
    }};
}

#[test]
fn products_validate_sku_version_and_base_changes() {
    let mut w = world();
    let owner = w.owner.clone();
    let (id, base, _) = w.product("ABC-1");
    let detail = catalog::get_product(&w.db, &owner, &id).unwrap();

    let mut same_sku = product_input(&detail);
    same_sku.sku = "abc-1".into();
    refused!(
        catalog::create_product(&mut w.db, &owner, &same_sku),
        OpsError::Conflict(_)
    );
    for bad in ["", "   ", "has\nnewline", "emoji😀"] {
        let mut input = product_input(&detail);
        input.sku = bad.into();
        refused!(
            catalog::create_product(&mut w.db, &owner, &input),
            OpsError::Invalid { field: "sku", .. }
        );
    }

    let mut renamed = product_input(&detail);
    renamed.name = "Renamed".into();
    let version = detail.product.version;
    let after = catalog::update_product(&mut w.db, &owner, &id, version, &renamed).unwrap();
    assert_eq!(after.product.name, "Renamed");
    refused!(
        catalog::update_product(&mut w.db, &owner, &id, version, &renamed),
        OpsError::Conflict(_)
    );

    // The carton conversion already depends on the base unit and precision.
    let mut rescaled = product_input(&after);
    rescaled.qty_scale = 2;
    refused!(
        catalog::update_product(&mut w.db, &owner, &id, after.product.version, &rescaled),
        OpsError::Conflict(_)
    );

    let off =
        catalog::set_product_active(&mut w.db, &owner, &id, after.product.version, false).unwrap();
    assert!(!off.product.is_active);
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    refused!(
        stock::create_document(
            &mut w.db,
            &owner,
            "inactive-01",
            &document(DocumentType::Receipt, &store, vec![line(&base, "1")])
        ),
        OpsError::Conflict(_)
    );
    let found = |status: &str| {
        let filter = ProductFilter {
            search: Some("renam".into()),
            status: Some(status.into()),
            ..Default::default()
        };
        catalog::list_products(&w.db, &owner, &filter)
            .unwrap()
            .items
            .len()
    };
    assert_eq!(
        (found("active"), found("inactive"), found("all")),
        (0, 1, 1)
    );
}

#[test]
fn a_new_product_may_change_its_base_until_something_depends_on_it() {
    let mut w = world();
    let owner = w.owner.clone();
    let (_, _, _) = w.product("SEED");
    let units = catalog::list_units(&w.db, &owner).unwrap();
    let id = |name: &str| units.iter().find(|u| u.name == name).unwrap().id.clone();
    let created = catalog::create_product(
        &mut w.db,
        &owner,
        &ProductInput {
            sku: "NEW".into(),
            name: "New".into(),
            description: None,
            category_id: None,
            base_unit_id: id("Piece"),
            qty_scale: 0,
        },
    )
    .unwrap();
    assert!(!created.base_locked);
    let mut input = product_input(&created);
    input.base_unit_id = id("Carton");
    input.qty_scale = 3;
    let changed =
        catalog::update_product(&mut w.db, &owner, &created.product.id, 1, &input).unwrap();
    assert_eq!(
        (changed.units.len(), changed.units[0].unit_name.as_str()),
        (1, "Carton")
    );

    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let unit = changed.units[0].id.clone();
    stock::create_document(
        &mut w.db,
        &owner,
        "scaled-0001",
        &document(DocumentType::Opening, &store, vec![line(&unit, "1.25")]),
    )
    .unwrap();
    assert_eq!(w.on_hand(&store, &created.product.id), "1.25");
    let locked = catalog::get_product(&w.db, &owner, &created.product.id).unwrap();
    assert!(locked.base_locked);
    input.qty_scale = 4;
    refused!(
        catalog::update_product(
            &mut w.db,
            &owner,
            &created.product.id,
            locked.product.version,
            &input
        ),
        OpsError::Conflict(_)
    );
    // And the database itself refuses, even if a service had a bug.
    let raw =
        w.db.transaction(|tx| tx.execute("UPDATE product SET qty_scale=4 WHERE sku='NEW'", []));
    assert!(raw.is_err());
}

#[test]
fn category_tree_stays_a_tree() {
    let mut w = world();
    let owner = w.owner.clone();
    let a = w.category("A", None);
    let b = w.category("B", Some(&a));
    let c = w.category("C", Some(&b));
    let input = |name: &str, parent: Option<&str>| CategoryInput {
        name: name.into(),
        parent_id: parent.map(str::to_owned),
    };
    refused!(
        catalog::update_category(&mut w.db, &owner, &a, 1, &input("A", Some(&c))),
        OpsError::Invalid {
            field: "parentId",
            ..
        }
    );
    refused!(
        catalog::update_category(&mut w.db, &owner, &a, 1, &input("A", Some(&a))),
        OpsError::Invalid {
            field: "parentId",
            ..
        }
    );
    refused!(
        catalog::create_category(&mut w.db, &owner, &input("b", Some(&a))),
        OpsError::Conflict(_)
    );
    refused!(
        catalog::set_category_active(&mut w.db, &owner, &a, 1, false),
        OpsError::Conflict(_)
    );

    let (product, _, _) = w.product("P");
    let detail = catalog::get_product(&w.db, &owner, &product).unwrap();
    let mut assigned = product_input(&detail);
    assigned.category_id = Some(c.clone());
    let detail = catalog::update_product(
        &mut w.db,
        &owner,
        &product,
        detail.product.version,
        &assigned,
    )
    .unwrap();
    refused!(
        catalog::set_category_active(&mut w.db, &owner, &c, 1, false),
        OpsError::Conflict(_)
    );
    let under_a = ProductFilter {
        category_id: Some(a.clone()),
        ..Default::default()
    };
    assert_eq!(
        catalog::list_products(&w.db, &owner, &under_a)
            .unwrap()
            .items
            .len(),
        1
    );

    assigned.category_id = None;
    catalog::update_product(
        &mut w.db,
        &owner,
        &product,
        detail.product.version,
        &assigned,
    )
    .unwrap();
    assert!(
        !catalog::set_category_active(&mut w.db, &owner, &c, 1, false)
            .unwrap()
            .is_active
    );
    refused!(
        catalog::create_category(&mut w.db, &owner, &input("D", Some(&c))),
        OpsError::Invalid { .. }
    );
}

#[test]
fn conversions_are_exact_and_history_keeps_its_meaning() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, _, carton) = w.product("P");
    let units = catalog::list_units(&w.db, &owner).unwrap();
    let carton_unit = units
        .iter()
        .find(|u| u.name == "Carton")
        .unwrap()
        .id
        .clone();
    let half = catalog::create_unit(
        &mut w.db,
        &owner,
        &catalog::UnitInput {
            name: "Third".into(),
            symbol: "1/3".into(),
        },
    )
    .unwrap();
    let conversion = |unit: &str, num, den| ProductUnitInput {
        unit_id: unit.to_owned(),
        factor_num: num,
        factor_den: den,
        for_sale: true,
        for_purchase: true,
    };
    refused!(
        catalog::add_product_unit(&mut w.db, &owner, &product, &conversion(&half.id, 1, 3)),
        OpsError::Invalid { .. }
    );
    refused!(
        catalog::add_product_unit(&mut w.db, &owner, &product, &conversion(&half.id, 0, 1)),
        OpsError::Invalid { .. }
    );
    refused!(
        catalog::add_product_unit(
            &mut w.db,
            &owner,
            &product,
            &conversion(&carton_unit, 12, 1)
        ),
        OpsError::Conflict(_)
    );

    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let posted = stock::create_document(
        &mut w.db,
        &owner,
        "history-001",
        &document(DocumentType::Opening, &store, vec![line(&carton, "2")]),
    )
    .unwrap();
    catalog::retire_product_unit(&mut w.db, &owner, &carton).unwrap();
    catalog::add_product_unit(
        &mut w.db,
        &owner,
        &product,
        &conversion(&carton_unit, 12, 1),
    )
    .unwrap();
    let kept = stock::get_document(&w.db, &owner, &posted.id).unwrap();
    assert_eq!(
        (
            kept.lines[0].entered_quantity.as_str(),
            kept.lines[0].quantity.as_str()
        ),
        ("2", "48")
    );
    refused!(
        stock::create_document(
            &mut w.db,
            &owner,
            "history-002",
            &document(DocumentType::Receipt, &store, vec![line(&carton, "1")])
        ),
        OpsError::NotFound(_)
    );
    let raw = w.db.transaction(|tx| {
        tx.execute(
            "UPDATE product_unit SET factor_num=10 WHERE id=?1",
            [&carton],
        )
    });
    assert!(raw.is_err());
}

#[test]
fn prices_never_overlap_and_never_rewrite_the_past() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, _, carton) = w.product("P");
    let input = |amount: &str, from: &str, to: Option<&str>| PriceInput {
        product_unit_id: carton.clone(),
        min_quantity: None,
        unit_price: amount.into(),
        valid_from: from.into(),
        valid_to: to.map(str::to_owned),
    };
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    refused!(
        pricing::set_price(
            &mut w.db,
            &owner,
            "price-0001",
            &input("100", "2020-01-01", None)
        ),
        OpsError::Invalid {
            field: "validFrom",
            ..
        }
    );
    refused!(
        pricing::set_price(
            &mut w.db,
            &owner,
            "price-0002",
            &input("1.005", &today, None)
        ),
        OpsError::Invalid {
            field: "unitPrice",
            ..
        }
    );
    refused!(
        pricing::set_price(
            &mut w.db,
            &owner,
            "price-0003",
            &input("100", "2099-02-30", None)
        ),
        OpsError::Invalid { .. }
    );
    refused!(
        pricing::set_price(
            &mut w.db,
            &owner,
            "price-0004",
            &input("100", "2099-02-02", Some("2099-02-01"))
        ),
        OpsError::Invalid {
            field: "validTo",
            ..
        }
    );

    pricing::set_price(&mut w.db, &owner, "price-0005", &input("100", &today, None)).unwrap();
    // A promotion in the middle: the ordinary price resumes afterwards.
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-0006",
        &input("80", "2099-06-01", Some("2099-06-30")),
    )
    .unwrap();
    let on = |w: &World, date: &str| {
        pricing::applicable_price(&w.db, &owner, &carton, "1", Some(date))
            .unwrap()
            .unwrap()
            .unit_price
    };
    assert_eq!(
        [
            on(&w, &today),
            on(&w, "2099-05-31"),
            on(&w, "2099-06-01"),
            on(&w, "2099-06-30"),
            on(&w, "2099-07-01")
        ],
        ["100", "100", "80", "80", "100"]
    );
    refused!(
        pricing::set_price(
            &mut w.db,
            &owner,
            "price-0007",
            &input("90", "2099-05-01", None)
        ),
        OpsError::Conflict(_)
    );

    let overlaps = w.count(
        "SELECT count(*) FROM price a JOIN price b ON a.product_unit_id=b.product_unit_id AND a.min_qty_base=b.min_qty_base
         AND a.id<b.id AND a.status='active' AND b.status='active'
         AND a.valid_from<=COALESCE(b.valid_to,'9999-12-31') AND b.valid_from<=COALESCE(a.valid_to,'9999-12-31')",
    );
    assert_eq!(overlaps, 0);
    let current = pricing::list_prices(&w.db, &owner, &product)
        .unwrap()
        .into_iter()
        .find(|p| p.state == "current")
        .unwrap();
    pricing::remove_price(&mut w.db, &owner, &current.id, "Entered in error").unwrap();
    refused!(
        pricing::remove_price(&mut w.db, &owner, &current.id, "Again"),
        OpsError::Conflict(_)
    );
    assert!(
        w.db.transaction(|tx| tx.execute("UPDATE price SET unit_price_minor=1", []))
            .is_err()
    );
    assert!(
        w.db.transaction(|tx| tx.execute("DELETE FROM price", []))
            .is_err()
    );
}

#[test]
fn stock_cannot_go_negative_and_a_failed_posting_leaves_nothing() {
    let mut w = world();
    let owner = w.owner.clone();
    let (first, first_base, _) = w.product("A");
    let (second, second_base, _) = w.product("B");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(
            DocumentType::Opening,
            &store,
            vec![line(&first_base, "10"), line(&second_base, "1")],
        ),
    )
    .unwrap();
    let before = (
        w.count("SELECT count(*) FROM stock_movement"),
        w.count("SELECT count(*) FROM stock_document"),
        w.count("SELECT count(*) FROM audit_log"),
        w.count("SELECT count(*) FROM command_receipt"),
    );

    // The first line alone would succeed; the second must undo it.
    let mut input = document(
        DocumentType::Adjustment,
        &store,
        vec![
            adjust(&first_base, "4", "decrease"),
            adjust(&second_base, "2", "decrease"),
        ],
    );
    input.post_now = true;
    let failed = stock::create_document(&mut w.db, &owner, "adjust-0001", &input);
    let Err(OpsError::InsufficientStock(message)) = failed else {
        panic!("{failed:?}")
    };
    assert!(
        message.contains("Product B") && message.contains("1 pc"),
        "{message}"
    );
    let after = (
        w.count("SELECT count(*) FROM stock_movement"),
        w.count("SELECT count(*) FROM stock_document"),
        w.count("SELECT count(*) FROM audit_log"),
        w.count("SELECT count(*) FROM command_receipt"),
    );
    assert_eq!(before, after);
    assert_eq!(
        (w.on_hand(&store, &first), w.on_hand(&store, &second)),
        ("10".into(), "1".into())
    );
    w.assert_ledger_sound();
}

#[test]
fn a_repeated_request_posts_once() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let shop = w.location(&branch, "Shop");
    let input = document(DocumentType::Receipt, &store, vec![line(&base, "5")]);
    let one = stock::create_document(&mut w.db, &owner, "receive-001", &input).unwrap();
    let two = stock::create_document(&mut w.db, &owner, "receive-001", &input).unwrap();
    assert_eq!(one.id, two.id);
    assert_eq!(w.on_hand(&store, &product), "5");
    let other = document(DocumentType::Receipt, &store, vec![line(&base, "6")]);
    refused!(
        stock::create_document(&mut w.db, &owner, "receive-001", &other),
        OpsError::Conflict(_)
    );

    let move_it = transfer(&store, &shop, &base, "2");
    let t = transfers::dispatch_transfer(&mut w.db, &owner, "transfer-01", &move_it).unwrap();
    transfers::dispatch_transfer(&mut w.db, &owner, "transfer-01", &move_it).unwrap();
    let receipt = ReceiptInput {
        transfer_id: t.id.clone(),
        note: None,
        lines: vec![ReceiptLineInput {
            transfer_line_id: t.lines[0].id.clone(),
            received: Some("1".into()),
            damaged: None,
            short: None,
            reason: None,
            in_base_units: false,
        }],
    };
    transfers::receive_transfer(&mut w.db, &owner, "arrival-001", &receipt).unwrap();
    transfers::receive_transfer(&mut w.db, &owner, "arrival-001", &receipt).unwrap();
    assert_eq!(
        (w.on_hand(&store, &product), w.on_hand(&shop, &product)),
        ("3".into(), "1".into())
    );

    // The ledger's own uniqueness is the last line of defence.
    let copy = w.db.transaction(|tx| tx.execute(
        "INSERT INTO stock_movement SELECT 'copy',business_id,branch_id,location_id,device_id,product_id,qty_base,movement_type,
         source_type,source_id,source_line_id,reverses_id,actor_user_id,occurred_at,business_date FROM stock_movement LIMIT 1", []));
    assert!(copy.is_err());
}

#[test]
fn opening_stock_is_once_unless_reversed() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let input =
        |quantity: &str| document(DocumentType::Opening, &store, vec![line(&base, quantity)]);
    let wrong = stock::create_document(&mut w.db, &owner, "opening-001", &input("100")).unwrap();
    refused!(
        stock::create_document(&mut w.db, &owner, "opening-002", &input("10")),
        OpsError::Conflict(_)
    );
    refused!(
        stock::reverse_document(&mut w.db, &owner, &wrong.id, " "),
        OpsError::Invalid { .. }
    );
    let reversed =
        stock::reverse_document(&mut w.db, &owner, &wrong.id, "Typed 100 instead of 10").unwrap();
    assert_eq!(
        (
            reversed.status.as_str(),
            w.on_hand(&store, &product).as_str()
        ),
        ("reversed", "0")
    );
    refused!(
        stock::reverse_document(&mut w.db, &owner, &wrong.id, "Twice"),
        OpsError::Conflict(_)
    );
    stock::create_document(&mut w.db, &owner, "opening-003", &input("10")).unwrap();
    let history = stock::list_movements(&w.db, &owner, &MovementFilter::default())
        .unwrap()
        .items;
    assert_eq!(history.len(), 3);
    assert!(history[2].is_reversed);

    // Stock that has since moved on cannot be reversed away.
    let shop = w.location(&branch, "Shop");
    let receipt = stock::create_document(
        &mut w.db,
        &owner,
        "receipt-001",
        &document(DocumentType::Receipt, &store, vec![line(&base, "5")]),
    )
    .unwrap();
    transfers::dispatch_transfer(
        &mut w.db,
        &owner,
        "transfer-01",
        &transfer(&store, &shop, &base, "12"),
    )
    .unwrap();
    refused!(
        stock::reverse_document(&mut w.db, &owner, &receipt.id, "Wrong"),
        OpsError::InsufficientStock(_)
    );
    w.assert_ledger_sound();
}

#[test]
fn adjustments_and_counts_need_someone_else_to_approve() {
    let mut w = world();
    let owner = w.owner.clone();
    let clerk = w.staff("clerk", "Inventory Clerk", None);
    let manager = w.staff("manager", "Store Manager", None);
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&base, "20")]),
    )
    .unwrap();

    let input = document(
        DocumentType::Adjustment,
        &store,
        vec![adjust(&base, "3", "decrease")],
    );
    let mut no_reason = input.clone();
    no_reason.reason = None;
    refused!(
        stock::create_document(&mut w.db, &clerk, "adjust-0000", &no_reason),
        OpsError::Invalid {
            field: "reason",
            ..
        }
    );
    let request = stock::create_document(&mut w.db, &clerk, "adjust-0001", &input).unwrap();
    assert_eq!(
        (
            request.status.as_str(),
            w.on_hand(&store, &product).as_str()
        ),
        ("pending", "20")
    );
    refused!(
        stock::approve_document(&mut w.db, &clerk, &request.id, None),
        OpsError::Denied { .. }
    );
    stock::approve_document(&mut w.db, &manager, &request.id, None).unwrap();
    assert_eq!(w.on_hand(&store, &product), "17");
    refused!(
        stock::approve_document(&mut w.db, &manager, &request.id, None),
        OpsError::Conflict(_)
    );

    let own = stock::create_document(&mut w.db, &manager, "adjust-0002", &input).unwrap();
    refused!(
        stock::approve_document(&mut w.db, &manager, &own.id, None),
        OpsError::Denied { .. }
    );
    let mut immediate = input.clone();
    immediate.post_now = true;
    refused!(
        stock::create_document(&mut w.db, &manager, "adjust-0003", &immediate),
        OpsError::Denied { .. }
    );
    let pending = DocumentFilter {
        status: Some("pending".into()),
        ..Default::default()
    };
    assert_eq!(
        stock::list_documents(&w.db, &owner, &pending)
            .unwrap()
            .len(),
        1
    );
    stock::reject_document(&mut w.db, &owner, &own.id, "Recount first").unwrap();
    assert_eq!(w.on_hand(&store, &product), "17");

    // A count compares with the moment the sheet was opened, so stock received
    // while counting is not lost.
    let sheet = stock::stock_position(&w.db, &clerk, &store).unwrap();
    stock::create_document(
        &mut w.db,
        &owner,
        "receipt-001",
        &document(DocumentType::Receipt, &store, vec![line(&base, "10")]),
    )
    .unwrap();
    let mut count = document(DocumentType::Count, &store, vec![line(&base, "15")]);
    refused!(
        stock::create_document(&mut w.db, &clerk, "count-00001", &count),
        OpsError::Invalid { .. }
    );
    count.counted_as_of = Some(sheet.as_of);
    let submitted = stock::create_document(&mut w.db, &clerk, "count-00002", &count).unwrap();
    let counted = &submitted.lines[0];
    assert_eq!(
        (
            counted.expected.as_deref(),
            counted.counted.as_deref(),
            counted.quantity.as_str()
        ),
        (Some("17"), Some("15"), "-2")
    );
    stock::approve_document(&mut w.db, &manager, &submitted.id, None).unwrap();
    assert_eq!(w.on_hand(&store, &product), "25");
    w.assert_ledger_sound();
}

#[test]
fn transfers_account_for_every_unit() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, carton) = w.product("A");
    let branch = w.main_branch();
    let (store, shop) = (w.location(&branch, "Store"), w.location(&branch, "Shop"));
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&carton, "2")]),
    )
    .unwrap();
    refused!(
        transfers::dispatch_transfer(
            &mut w.db,
            &owner,
            "transfer-00",
            &transfer(&store, &store, &base, "1")
        ),
        OpsError::Invalid { .. }
    );
    refused!(
        transfers::dispatch_transfer(
            &mut w.db,
            &owner,
            "transfer-01",
            &transfer(&store, &shop, &carton, "3")
        ),
        OpsError::InsufficientStock(_)
    );

    let t = transfers::dispatch_transfer(
        &mut w.db,
        &owner,
        "transfer-02",
        &transfer(&store, &shop, &carton, "1"),
    )
    .unwrap();
    let cancelled =
        transfers::cancel_transfer(&mut w.db, &owner, &t.id, "Truck broke down").unwrap();
    assert_eq!(
        (
            cancelled.status.as_str(),
            w.on_hand(&store, &product).as_str()
        ),
        ("cancelled", "48")
    );

    let t = transfers::dispatch_transfer(
        &mut w.db,
        &owner,
        "transfer-03",
        &transfer(&store, &shop, &carton, "1"),
    )
    .unwrap();
    let arrive = |received: &str, short: &str, reason: &str| ReceiptInput {
        transfer_id: t.id.clone(),
        note: None,
        lines: vec![ReceiptLineInput {
            transfer_line_id: t.lines[0].id.clone(),
            received: Some(received.into()),
            damaged: None,
            short: Some(short.into()),
            reason: Some(reason.into()),
            in_base_units: true,
        }],
    };
    refused!(
        transfers::receive_transfer(&mut w.db, &owner, "arrival-001", &arrive("25", "0", "")),
        OpsError::Invalid { .. }
    );
    refused!(
        transfers::receive_transfer(&mut w.db, &owner, "arrival-002", &arrive("20", "4", "")),
        OpsError::Invalid {
            field: "reason",
            ..
        }
    );
    let partial =
        transfers::receive_transfer(&mut w.db, &owner, "arrival-003", &arrive("20", "0", ""))
            .unwrap();
    assert_eq!(
        (
            partial.status.as_str(),
            partial.lines[0].outstanding.as_str()
        ),
        ("in_transit", "4")
    );
    refused!(
        transfers::cancel_transfer(&mut w.db, &owner, &t.id, "Too late"),
        OpsError::Conflict(_)
    );
    let done = transfers::receive_transfer(
        &mut w.db,
        &owner,
        "arrival-004",
        &arrive("0", "4", "Lost on the road"),
    )
    .unwrap();
    assert_eq!(
        (done.status.as_str(), w.on_hand(&shop, &product).as_str()),
        ("completed", "20")
    );

    let mut direct = transfer(&store, &shop, &base, "4");
    direct.receive_now = true;
    let direct = transfers::dispatch_transfer(&mut w.db, &owner, "transfer-04", &direct).unwrap();
    assert_eq!(
        (direct.status.as_str(), w.on_hand(&shop, &product).as_str()),
        ("completed", "24")
    );
    w.assert_ledger_sound();
}

#[test]
fn locations_with_stock_or_open_work_stay_active() {
    let mut w = world();
    let owner = w.owner.clone();
    let (_, base, _) = w.product("A");
    let branch = w.main_branch();
    let (store, shop) = (w.location(&branch, "Store"), w.location(&branch, "Shop"));
    let duplicate = LocationInput {
        branch_id: branch.clone(),
        kind: "warehouse".into(),
        name: "store".into(),
        address: None,
        notes: None,
    };
    refused!(
        locations::create_location(&mut w.db, &owner, &duplicate),
        OpsError::Conflict(_)
    );
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&base, "2")]),
    )
    .unwrap();
    refused!(
        locations::set_location_active(&mut w.db, &owner, &store, 1, false),
        OpsError::Conflict(_)
    );
    let t = transfers::dispatch_transfer(
        &mut w.db,
        &owner,
        "transfer-01",
        &transfer(&store, &shop, &base, "2"),
    )
    .unwrap();
    refused!(
        locations::set_location_active(&mut w.db, &owner, &store, 1, false),
        OpsError::Conflict(_)
    );
    refused!(
        locations::set_location_active(&mut w.db, &owner, &shop, 1, false),
        OpsError::Conflict(_)
    );
    transfers::receive_transfer(
        &mut w.db,
        &owner,
        "arrival-001",
        &ReceiptInput {
            transfer_id: t.id,
            note: None,
            lines: vec![ReceiptLineInput {
                transfer_line_id: t.lines[0].id.clone(),
                received: Some("2".into()),
                damaged: None,
                short: None,
                reason: None,
                in_base_units: false,
            }],
        },
    )
    .unwrap();
    assert!(
        !locations::set_location_active(&mut w.db, &owner, &store, 1, false)
            .unwrap()
            .is_active
    );
    refused!(
        stock::create_document(
            &mut w.db,
            &owner,
            "receipt-001",
            &document(DocumentType::Receipt, &store, vec![line(&base, "2")])
        ),
        OpsError::Conflict(_)
    );
    let north = locations::create_branch(&mut w.db, &owner, "north", "North branch").unwrap();
    assert_eq!(north.code, "NORTH");
    let moved = LocationInput {
        branch_id: north.id,
        kind: "warehouse".into(),
        name: "Store".into(),
        address: None,
        notes: None,
    };
    refused!(
        locations::update_location(&mut w.db, &owner, &store, 2, &moved),
        OpsError::Conflict(_)
    );
}

#[test]
fn roles_are_enforced_and_denials_are_recorded() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let cashier = w.staff("cashier", "Cashier", None);
    let clerk = w.staff("clerk", "Inventory Clerk", None);
    let detail = catalog::get_product(&w.db, &cashier, &product).unwrap();

    refused!(
        stock::list_balances(&w.db, &cashier, &BalanceFilter::default()),
        OpsError::Denied { .. }
    );
    refused!(
        locations::list_locations(&w.db, &cashier),
        OpsError::Denied { .. }
    );
    refused!(
        pricing::list_prices(&w.db, &clerk, &product),
        OpsError::Denied { .. }
    );
    refused!(
        audit::search(&w.db, &clerk, &AuditFilter::default()),
        OpsError::Denied { .. }
    );
    refused!(
        catalog::update_product(
            &mut w.db,
            &clerk,
            &product,
            detail.product.version,
            &product_input(&detail)
        ),
        OpsError::Denied { .. }
    );
    refused!(
        stock::create_document(
            &mut w.db,
            &clerk,
            "opening-001",
            &document(DocumentType::Opening, &store, vec![line(&base, "1")])
        ),
        OpsError::Denied { .. }
    );
    let receipt = stock::create_document(
        &mut w.db,
        &clerk,
        "receipt-001",
        &document(DocumentType::Receipt, &store, vec![line(&base, "1")]),
    )
    .unwrap();
    refused!(
        stock::reverse_document(&mut w.db, &clerk, &receipt.id, "No"),
        OpsError::Denied { .. }
    );

    let denied = audit::search(
        &w.db,
        &owner,
        &AuditFilter {
            category: Some("denied".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(denied.events.len(), 3);
    assert_eq!(denied.events[0].actor_name, "clerk");

    // Taking the account or the employee out of use ends access at once.
    w.db.transaction(|tx| {
        tx.execute(
            "UPDATE app_user SET status='disabled' WHERE id='user-clerk'",
            [],
        )
    })
    .unwrap();
    refused!(
        catalog::list_products(&w.db, &clerk, &ProductFilter::default()),
        OpsError::NotAuthenticated
    );
    w.db.transaction(|tx| tx.execute(
        "INSERT INTO employee(id,business_id,employee_number,full_name,linked_user_id,status,created_at,updated_at)
         VALUES ('e1',?1,'E1','Cashier','user-cashier','inactive','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')", [&owner.business_id])).unwrap();
    refused!(
        catalog::list_products(&w.db, &cashier, &ProductFilter::default()),
        OpsError::NotAuthenticated
    );
}

#[test]
fn a_branch_role_sees_and_changes_only_its_branch() {
    let mut w = world();
    let owner = w.owner.clone();
    let (_, base, _) = w.product("A");
    let main = w.main_branch();
    let north = locations::create_branch(&mut w.db, &owner, "NORTH", "North")
        .unwrap()
        .id;
    let (here, there) = (
        w.location(&main, "Main store"),
        w.location(&north, "North store"),
    );
    for (request, location) in [("opening-001", &here), ("opening-002", &there)] {
        stock::create_document(
            &mut w.db,
            &owner,
            request,
            &document(DocumentType::Opening, location, vec![line(&base, "9")]),
        )
        .unwrap();
    }
    let manager = w.staff("north", "Store Manager", Some(&north));
    let seen: Vec<_> = locations::list_locations(&w.db, &manager)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(seen, ["North store"]);
    assert_eq!(
        stock::list_balances(&w.db, &manager, &BalanceFilter::default())
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        stock::list_movements(&w.db, &manager, &MovementFilter::default())
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        stock::list_documents(&w.db, &manager, &DocumentFilter::default())
            .unwrap()
            .len(),
        1
    );
    refused!(
        stock::stock_position(&w.db, &manager, &here),
        OpsError::Denied { .. }
    );
    refused!(
        stock::create_document(
            &mut w.db,
            &manager,
            "receipt-001",
            &document(DocumentType::Receipt, &here, vec![line(&base, "1")])
        ),
        OpsError::Denied { .. }
    );
    refused!(
        transfers::dispatch_transfer(
            &mut w.db,
            &manager,
            "transfer-01",
            &transfer(&here, &there, &base, "1")
        ),
        OpsError::Denied { .. }
    );
    // The catalogue is shared, so a branch role may read it but not change it.
    refused!(
        catalog::create_category(
            &mut w.db,
            &manager,
            &CategoryInput {
                name: "X".into(),
                parent_id: None
            }
        ),
        OpsError::Denied { .. }
    );
    // Sending to another branch is allowed; receiving there is not.
    let t = transfers::dispatch_transfer(
        &mut w.db,
        &manager,
        "transfer-02",
        &transfer(&there, &here, &base, "1"),
    )
    .unwrap();
    assert!(!t.can_receive);
}

#[test]
fn another_business_is_invisible() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let posted = stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&base, "9")]),
    )
    .unwrap();
    w.db.transaction(|tx| {
        tx.execute_batch(
            "INSERT INTO business(id,name,created_at,updated_at) VALUES ('other','Other','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z');
             INSERT INTO app_user(id,business_id,login,display_name,password_hash,created_at,updated_at)
               VALUES ('boss','other','boss','Boss','x','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z');
             INSERT INTO branch(id,business_id,code,name,created_at,updated_at)
               VALUES ('ob','other','MAIN','Main','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z');
             INSERT INTO device(id,business_id,branch_id,kind,number_prefix,created_at,updated_at)
               VALUES ('od','other','ob','hub','MAIN','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z');
             UPDATE business SET owner_user_id='boss',status='active' WHERE id='other';",
        )
    })
    .unwrap();
    let boss = bm_core::actor::Actor {
        business_id: "other".into(),
        user_id: "boss".into(),
        session_id: "s".into(),
        is_owner: true,
    };
    assert!(
        catalog::list_products(&w.db, &boss, &ProductFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        stock::list_balances(&w.db, &boss, &BalanceFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        audit::search(&w.db, &boss, &AuditFilter::default())
            .unwrap()
            .events
            .is_empty()
    );
    refused!(
        catalog::get_product(&w.db, &boss, &product),
        OpsError::NotFound(_)
    );
    refused!(
        stock::get_document(&w.db, &boss, &posted.id),
        OpsError::NotFound(_)
    );
    refused!(
        stock::reverse_document(&mut w.db, &boss, &posted.id, "Theirs"),
        OpsError::NotFound(_)
    );
    refused!(
        stock::create_document(
            &mut w.db,
            &boss,
            "receipt-001",
            &document(DocumentType::Receipt, &store, vec![line(&base, "1")])
        ),
        OpsError::NotFound(_)
    );
    // Claiming ownership of someone else's business does not work either.
    let forged = bm_core::actor::Actor {
        business_id: owner.business_id.clone(),
        ..boss
    };
    assert!(catalog::list_products(&w.db, &forged, &ProductFilter::default()).is_err());
}

#[test]
fn history_cannot_be_edited_and_balances_can_be_rebuilt() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&base, "9")]),
    )
    .unwrap();
    for sql in [
        "UPDATE stock_movement SET qty_base=1",
        "DELETE FROM stock_movement",
        "UPDATE stock_document_line SET qty_base=1",
        "DELETE FROM stock_document",
        "UPDATE audit_log SET action='x'",
        "DELETE FROM audit_log",
    ] {
        assert!(w.db.transaction(|tx| tx.execute(sql, [])).is_err(), "{sql}");
    }
    w.db.transaction(|tx| tx.execute("UPDATE stock_balance SET on_hand_base=1", []))
        .unwrap();
    let business = owner.business_id.clone();
    assert!(
        w.db.read(|c| stock::balance_mismatches(c, &business))
            .unwrap()
            > 0
    );
    w.db.transaction(|tx| stock::rebuild_balances(tx, &business))
        .unwrap();
    assert_eq!(w.on_hand(&store, &product), "9");
    w.assert_ledger_sound();
}

#[test]
fn sales_integration_points_use_the_same_ledger() {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, base, _) = w.product("A");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-001",
        &document(DocumentType::Opening, &store, vec![line(&base, "9")]),
    )
    .unwrap();
    let sell = |w: &mut World, line: &str, qty| {
        context::write(&mut w.db, &owner, "Sell", |s| {
            stock::post_sale_issue(s, &store, &product, qty, "sale-1", line)
        })
    };
    sell(&mut w, "line-1", 4).unwrap();
    assert!(
        sell(&mut w, "line-1", 4).is_err(),
        "one sale line posts once"
    );
    assert!(matches!(
        sell(&mut w, "line-2", 6),
        Err(OpsError::InsufficientStock(_))
    ));
    context::write(&mut w.db, &owner, "Return", |s| {
        stock::post_sale_return(s, &store, &product, 1, "return-1", "line-1")
    })
    .unwrap();
    assert_eq!(w.on_hand(&store, &product), "6");
    w.assert_ledger_sound();
}

#[test]
fn audit_filters_narrow_real_events() {
    let mut w = world();
    let owner = w.owner.clone();
    w.product("SKU-ALPHA");
    w.product("SKU-BETA");
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    let find = |filter: AuditFilter| audit::search(&w.db, &owner, &filter).unwrap();
    let alpha = find(AuditFilter {
        search: Some("alpha".into()),
        category: Some("products".into()),
        ..Default::default()
    });
    assert!(
        !alpha.events.is_empty()
            && alpha
                .events
                .iter()
                .all(|e| format!("{e:?}").to_lowercase().contains("alpha"))
    );
    assert!(
        find(AuditFilter {
            date_to: Some("2001-01-01".into()),
            ..Default::default()
        })
        .events
        .is_empty()
    );
    assert!(
        !find(AuditFilter {
            date_from: Some(today.clone()),
            date_to: Some(today),
            ..Default::default()
        })
        .events
        .is_empty()
    );
    assert!(
        find(AuditFilter {
            actor_user_id: Some("nobody".into()),
            ..Default::default()
        })
        .events
        .is_empty()
    );
    let first = find(AuditFilter {
        limit: Some(2),
        ..Default::default()
    });
    let second = find(AuditFilter {
        limit: Some(2),
        offset: Some(2),
        ..Default::default()
    });
    assert!(first.has_more && first.events[1].id != second.events[0].id);
}
