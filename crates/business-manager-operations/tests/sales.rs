//! Sales, payments, customer balances and returns on the encrypted database.

mod common;

use std::sync::{Arc, Barrier};

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::audit::{self, AuditFilter};
use business_manager_operations::catalog;
use business_manager_operations::customers::{self, Customer, CustomerFilter, CustomerInput};
use business_manager_operations::locations;
use business_manager_operations::payments::{
    self, AllocationInput, ApplyCreditInput, Method, PaymentInput, RefundCreditInput, Tender,
};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::returns::{self, Disposition, ReturnInput, ReturnLineInput};
use business_manager_operations::sales::{
    self, DraftRef, PostSaleInput, Sale, SaleFilter, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::stock::{self, DocumentType, MovementFilter};
use business_manager_operations::{OpsError, context};
use common::*;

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

/// A product at 1,000 a piece and 20,000 a carton of 24 (18,000 from 10 cartons),
/// with 480 pieces in the store.
struct Shop {
    w: World,
    owner: Actor,
    branch: String,
    store: String,
    product: String,
    piece: String,
    carton: String,
}

fn price(w: &mut World, unit: &str, min: Option<&str>, amount: &str) {
    let owner = w.owner.clone();
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    let request = format!("price-{unit}-{}", min.unwrap_or("any"));
    pricing::set_price(
        &mut w.db,
        &owner,
        &request,
        &PriceInput {
            product_unit_id: unit.into(),
            min_quantity: min.map(str::to_owned),
            unit_price: amount.into(),
            valid_from: today,
            valid_to: None,
        },
    )
    .unwrap();
}

fn shop() -> Shop {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, piece, carton) = w.product("SODA");
    price(&mut w, &piece, None, "1000");
    price(&mut w, &carton, None, "20000");
    price(&mut w, &carton, Some("10"), "18000");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    stock::create_document(
        &mut w.db,
        &owner,
        "opening-soda",
        &document(DocumentType::Opening, &store, vec![line(&carton, "20")]),
    )
    .unwrap();
    Shop {
        w,
        owner,
        branch,
        store,
        product,
        piece,
        carton,
    }
}

fn item(unit: &str, quantity: &str) -> SaleLineInput {
    SaleLineInput {
        product_unit_id: unit.into(),
        quantity: quantity.into(),
        unit_price: None,
        discount: None,
    }
}

fn cash() -> Tender {
    Tender {
        method: Method::Cash,
        reference: None,
        allow_repeated_reference: false,
    }
}

impl Shop {
    fn cart(&self, customer: Option<&str>, lines: Vec<SaleLineInput>) -> SaleInput {
        SaleInput {
            location_id: self.store.clone(),
            customer_id: customer.map(str::to_owned),
            note: None,
            lines,
        }
    }

    fn post(
        &mut self,
        request: &str,
        cart: SaleInput,
        total: &str,
        paid: Option<&str>,
    ) -> Result<Sale, OpsError> {
        let owner = self.owner.clone();
        self.post_as(&owner, request, cart, total, paid)
    }

    fn post_as(
        &mut self,
        actor: &Actor,
        request: &str,
        cart: SaleInput,
        total: &str,
        paid: Option<&str>,
    ) -> Result<Sale, OpsError> {
        sales::post_sale(
            &mut self.w.db,
            actor,
            request,
            &PostSaleInput {
                draft: None,
                sale: Some(cart),
                expected_total: total.into(),
                use_credit: None,
                payment: paid.map(|amount| SalePayment {
                    amount: amount.into(),
                    tender: cash(),
                }),
            },
        )
    }

    /// A customer who may buy on credit without a limit.
    fn customer(&mut self, name: &str) -> String {
        let owner = self.owner.clone();
        let c = customers::create_customer(
            &mut self.w.db,
            &owner,
            &CustomerInput {
                name: name.into(),
                phone: None,
                note: None,
            },
        )
        .unwrap();
        customers::configure_credit(&mut self.w.db, &owner, &c.id, c.version, true, None).unwrap();
        c.id
    }

    fn account(&self, id: &str) -> Customer {
        customers::get_customer(&self.w.db, &self.owner, id).unwrap()
    }

    fn owes(&self, id: &str) -> (String, String, String) {
        let c = self.account(id);
        (c.owed, c.credit, c.balance)
    }

    fn pay(
        &mut self,
        request: &str,
        customer: &str,
        amount: &str,
    ) -> Result<payments::Payment, OpsError> {
        let input = self.payment(customer, amount);
        payments::record_payment(&mut self.w.db, &self.owner, request, &input)
    }

    fn pay_as(
        &mut self,
        actor: &Actor,
        request: &str,
        input: PaymentInput,
    ) -> Result<payments::Payment, OpsError> {
        payments::record_payment(&mut self.w.db, actor, request, &input)
    }

    fn draft_as(
        &mut self,
        actor: &Actor,
        request: &str,
        at: Option<&DraftRef>,
        cart: SaleInput,
    ) -> Result<Sale, OpsError> {
        sales::save_draft(&mut self.w.db, actor, request, at, &cart)
    }

    fn payment(&self, customer: &str, amount: &str) -> PaymentInput {
        PaymentInput {
            customer_id: customer.into(),
            branch_id: self.branch.clone(),
            amount: amount.into(),
            tender: cash(),
            note: None,
            allocations: None,
        }
    }

    fn give_back(
        &mut self,
        request: &str,
        sale: &Sale,
        quantity: &str,
        refund: bool,
    ) -> Result<returns::SaleReturn, OpsError> {
        let input = back(sale, quantity, Disposition::Restock, refund);
        returns::post_return(&mut self.w.db, &self.owner, request, &input)
    }

    fn sale(&self, id: &str) -> Sale {
        sales::get_sale(&self.w.db, &self.owner, id).unwrap()
    }

    fn stock(&self) -> String {
        self.w.on_hand(&self.store, &self.product)
    }

    /// Every way of adding up the books must agree.
    fn reconcile(&mut self) {
        let sum = |column: &str, from: &str| {
            self.w
                .count(&format!("SELECT COALESCE(sum({column}),0) FROM {from}"))
        };
        let owed = sum("outstanding_minor", "sale_balance");
        let credit = sum("available_minor", "customer_credit_balance");
        let sold = sum("total_minor", "sale WHERE status='posted'");
        let returned = sum("total_minor", "sale_return");
        let paid = sum(
            "amount_minor",
            "payment p WHERE direction='in' AND NOT EXISTS (SELECT 1 FROM payment_reversal v WHERE v.payment_id=p.id)",
        );
        let refunded = sum("amount_minor", "payment WHERE direction='out'");
        assert_eq!(
            owed - credit,
            sold - returned - paid + refunded,
            "books do not reconcile"
        );
        for c in customers::list_customers(&self.w.db, &self.owner, &CustomerFilter::default())
            .unwrap()
            .items
        {
            let statement =
                customers::customer_statement(&self.w.db, &self.owner, &c.id, None, None).unwrap();
            assert_eq!(
                statement.closing_balance, c.balance,
                "statement of {}",
                c.name
            );
        }
        self.w.assert_ledger_sound();
    }
}

fn back(sale: &Sale, quantity: &str, disposition: Disposition, refund: bool) -> ReturnInput {
    ReturnInput {
        sale_id: sale.summary.id.clone(),
        reason: "Not needed".into(),
        lines: vec![ReturnLineInput {
            sale_line_id: sale.lines[0].id.clone(),
            quantity: quantity.into(),
            in_base_units: false,
            disposition,
            note: None,
        }],
        refund: refund.then(cash),
    }
}

// 1, 3, 4: a paid sale with several products and tier prices.
#[test]
fn cash_sale_of_several_products_uses_tier_prices_and_issues_stock() {
    let mut s = shop();
    let owner = s.owner.clone();
    let (soap, soap_piece, _) = s.w.product("SOAP");
    price(&mut s.w, &soap_piece, None, "2,500.50");
    stock::create_document(
        &mut s.w.db,
        &owner,
        "opening-soap",
        &document(
            DocumentType::Opening,
            &s.store,
            vec![line(&soap_piece, "10")],
        ),
    )
    .unwrap();

    let cart = s.cart(
        None,
        vec![
            item(&s.carton, "10"),
            item(&s.piece, "5"),
            item(&soap_piece, "2"),
        ],
    );
    let quote = sales::quote_sale(&s.w.db, &owner, &cart).unwrap();
    // 10 x 18,000 (tier) + 5 x 1,000 + 2 x 2,500.50
    assert_eq!(quote.total, "190,001");
    assert_eq!(quote.lines[0].unit_price, "18,000");
    assert!(quote.lines.iter().all(|l| l.enough_stock && !l.is_override));

    let sale = s
        .post("sale-000001", cart, "190,001", Some("190001"))
        .unwrap();
    assert_eq!(sale.summary.number.as_deref(), Some("MAIN-SAL-000001"));
    assert_eq!(
        (
            sale.summary.payment_state,
            sale.summary.outstanding.as_str()
        ),
        (Some("paid"), "0")
    );
    assert_eq!(sale.payments[0].number, "MAIN-PAY-000001");
    assert_eq!(
        (s.stock(), s.w.on_hand(&s.store, &soap)),
        ("235".into(), "8".into())
    );
    // Below the tier the ordinary price applies.
    let cart = s.cart(None, vec![item(&s.carton, "9")]);
    assert_eq!(
        sales::quote_sale(&s.w.db, &owner, &cart).unwrap().total,
        "180,000"
    );

    let history = stock::list_movements(
        &s.w.db,
        &owner,
        &MovementFilter {
            product_id: Some(soap),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (
            history.items[0].movement_type.as_str(),
            history.items[0].source_number.as_str()
        ),
        ("sale", "MAIN-SAL-000001")
    );
    s.reconcile();

    // It is all there after a restart, and later price changes do not touch it.
    price(&mut s.w, &soap_piece, Some("2"), "1");
    let (file, id) = (path(&s.w.dir), sale.summary.id.clone());
    s.w.db = Database::open(&file, &KEY).unwrap();
    assert_eq!(s.sale(&id).summary.total, "190,001");
}

// 2, 8, 9: credit, then partial and full payment.
#[test]
fn credit_sale_is_paid_off_in_parts() {
    let mut s = shop();
    let juma = s.customer("Juma");
    let one = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    let two = s
        .post(
            "sale-000002",
            s.cart(Some(&juma), vec![item(&s.carton, "2")]),
            "40000",
            Some("10000"),
        )
        .unwrap();
    assert_eq!(
        (one.summary.payment_state, two.summary.payment_state),
        (Some("unpaid"), Some("part_paid"))
    );
    assert_eq!(s.owes(&juma).0, "50,000");

    // The oldest sale is settled first.
    let payment = s.pay("pay-000001", &juma, "25000").unwrap();
    assert_eq!(
        payment
            .allocations
            .iter()
            .map(|a| a.amount.as_str())
            .collect::<Vec<_>>(),
        ["20,000", "5,000"]
    );
    assert_eq!(s.sale(&one.summary.id).summary.payment_state, Some("paid"));
    assert_eq!(s.sale(&two.summary.id).summary.outstanding, "25,000");
    s.pay("pay-000002", &juma, "25,000").unwrap();
    assert_eq!(s.owes(&juma), ("0".into(), "0".into(), "0".into()));
    assert_eq!(s.sale(&two.summary.id).summary.payment_state, Some("paid"));
    refused!(
        s.pay("pay-000003", &juma, "1"),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    s.reconcile();
}

#[test]
fn a_payment_can_name_its_sales_but_never_overpay() {
    let mut s = shop();
    let owner = s.owner.clone();
    let (juma, asha) = (s.customer("Juma"), s.customer("Asha"));
    let one = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    let two = s
        .post(
            "sale-000002",
            s.cart(Some(&juma), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    let hers = s
        .post(
            "sale-000003",
            s.cart(Some(&asha), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    let mut input = s.payment(&juma, "15000");
    let part = |sale: &Sale, amount: &str| AllocationInput {
        sale_id: sale.summary.id.clone(),
        amount: amount.into(),
    };
    let mut attempt = |s: &mut Shop, parts: Vec<AllocationInput>, request: &str| {
        input.allocations = Some(parts);
        payments::record_payment(&mut s.w.db, &owner, request, &input)
    };
    refused!(
        attempt(&mut s, vec![part(&two, "10000")], "pay-000001"),
        OpsError::Invalid {
            field: "allocations",
            ..
        }
    );
    refused!(
        attempt(
            &mut s,
            vec![part(&two, "10000"), part(&two, "5000")],
            "pay-000002"
        ),
        OpsError::Invalid { .. }
    );
    refused!(
        attempt(&mut s, vec![part(&hers, "15000")], "pay-000003"),
        OpsError::NotFound(_)
    );
    attempt(&mut s, vec![part(&two, "15000")], "pay-000004").unwrap();
    assert_eq!(
        (
            s.sale(&one.summary.id).summary.outstanding,
            s.sale(&two.summary.id).summary.outstanding
        ),
        ("20,000".into(), "5,000".into())
    );
    for bad in ["0", "-5", "1.005", "abc", "25000.01"] {
        refused!(s.pay("pay-000005", &juma, bad), OpsError::Invalid { .. });
    }
    assert_eq!(s.w.count("SELECT count(*) FROM payment"), 1);
    s.reconcile();
}

// 10: repeated requests and repeated references.
#[test]
fn a_payment_is_never_posted_twice() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    s.post(
        "sale-000001",
        s.cart(Some(&juma), vec![item(&s.carton, "2")]),
        "40000",
        None,
    )
    .unwrap();
    let mut input = s.payment(&juma, "10000");
    input.tender = Tender {
        method: Method::MobileMoney,
        reference: Some("QX12".into()),
        allow_repeated_reference: false,
    };
    let first = payments::record_payment(&mut s.w.db, &owner, "pay-000001", &input).unwrap();
    let again = payments::record_payment(&mut s.w.db, &owner, "pay-000001", &input).unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(s.owes(&juma).0, "30,000");
    // The same form with another amount, and another form with the same reference.
    let changed = PaymentInput {
        amount: "9000".into(),
        ..input.clone()
    };
    refused!(
        payments::record_payment(&mut s.w.db, &owner, "pay-000001", &changed),
        OpsError::Conflict(_)
    );
    input.tender.reference = Some("qx12".into());
    refused!(
        payments::record_payment(&mut s.w.db, &owner, "pay-000002", &input),
        OpsError::Conflict(_)
    );
    input.tender.allow_repeated_reference = true;
    payments::record_payment(&mut s.w.db, &owner, "pay-000003", &input).unwrap();
    assert_eq!(
        (
            s.owes(&juma).0.as_str(),
            s.w.audit_count("payment.received")
        ),
        ("20,000", 2)
    );

    // Even raw SQL cannot settle more than was paid or is owed.
    let copy = s.w.db.transaction(|tx| tx.execute(
        "INSERT INTO allocation SELECT 'copy',business_id,payment_id,credit_id,sale_id,refund_payment_id,amount_minor,created_by,created_at FROM allocation LIMIT 1", []));
    assert!(copy.is_err());
    s.reconcile();
}

#[test]
fn a_mistaken_payment_is_reversed_once_and_owed_again() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    s.post(
        "sale-000001",
        s.cart(Some(&juma), vec![item(&s.carton, "1")]),
        "20000",
        None,
    )
    .unwrap();
    let payment = s.pay("pay-000001", &juma, "20000").unwrap();
    refused!(
        payments::reverse_payment(&mut s.w.db, &owner, &payment.id, " "),
        OpsError::Invalid {
            field: "reason",
            ..
        }
    );
    let reversed =
        payments::reverse_payment(&mut s.w.db, &owner, &payment.id, "Wrong customer").unwrap();
    assert!(reversed.is_reversed && !reversed.can_reverse);
    assert_eq!(s.owes(&juma).0, "20,000");
    refused!(
        payments::reverse_payment(&mut s.w.db, &owner, &payment.id, "Again"),
        OpsError::Conflict(_)
    );
    s.pay("pay-000002", &juma, "20000").unwrap();
    let statement = customers::customer_statement(&s.w.db, &owner, &juma, None, None).unwrap();
    let kinds: Vec<_> = statement
        .entries
        .iter()
        .map(|e| (e.kind.as_str(), e.balance.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("sale", "20,000"),
            ("payment", "0"),
            ("payment_reversal", "20,000"),
            ("payment", "0")
        ]
    );
    let walk_in = s
        .post(
            "sale-000002",
            s.cart(None, vec![item(&s.piece, "1")]),
            "1000",
            Some("1000"),
        )
        .unwrap();
    refused!(
        payments::reverse_payment(&mut s.w.db, &owner, &walk_in.payments[0].id, "No"),
        OpsError::Conflict(_)
    );
    s.reconcile();
}

// 5, 7: stock limits and rollback.
#[test]
fn a_sale_that_fails_leaves_nothing_behind() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    let (_, scarce, _) = s.w.product("SCARCE");
    price(&mut s.w, &scarce, None, "100");
    stock::create_document(
        &mut s.w.db,
        &owner,
        "opening-0002",
        &document(DocumentType::Opening, &s.store, vec![line(&scarce, "1")]),
    )
    .unwrap();
    let tables = [
        "sale",
        "sale_line",
        "payment",
        "allocation",
        "stock_movement",
        "audit_log",
        "command_receipt",
    ];
    let snapshot = |s: &Shop| tables.map(|t| s.w.count(&format!("SELECT count(*) FROM {t}")));
    let before = snapshot(&s);

    // The first line alone would succeed; the second has too little stock.
    let failed = s.post(
        "sale-000001",
        s.cart(None, vec![item(&s.carton, "1"), item(&scarce, "2")]),
        "20200",
        Some("20200"),
    );
    let Err(OpsError::InsufficientStock(message)) = failed else {
        panic!("{failed:?}")
    };
    assert!(
        message.contains("SCARCE") && message.contains("1 pc"),
        "{message}"
    );
    // Two units of one product share the same stock.
    refused!(
        s.post(
            "sale-000002",
            s.cart(None, vec![item(&s.carton, "20"), item(&s.piece, "1")]),
            "361000",
            Some("361000")
        ),
        OpsError::InsufficientStock(_)
    );
    let quote = sales::quote_sale(
        &s.w.db,
        &owner,
        &s.cart(None, vec![item(&s.carton, "20"), item(&s.piece, "1")]),
    )
    .unwrap();
    assert!(quote.lines.iter().all(|l| !l.enough_stock));
    // Stock would be fine, but the payment fails after it was issued.
    refused!(
        s.post(
            "sale-000003",
            s.cart(None, vec![item(&s.piece, "1")]),
            "1000",
            Some("900")
        ),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    refused!(
        s.post(
            "sale-000004",
            s.cart(None, vec![item(&s.piece, "1")]),
            "1000",
            Some("5000")
        ),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    refused!(
        s.post(
            "sale-000005",
            s.cart(Some(&juma), vec![item(&s.piece, "1")]),
            "999",
            None
        ),
        OpsError::Conflict(_)
    );
    assert_eq!(snapshot(&s), before);
    assert_eq!(s.stock(), "480");
    s.reconcile();
}

// 6: bad lines.
#[test]
fn invalid_products_units_and_quantities_are_refused() {
    let mut s = shop();
    let owner = s.owner.clone();
    let (unpriced, unpriced_piece, _) = s.w.product("NOPRICE");
    let quote = |s: &Shop, lines| sales::quote_sale(&s.w.db, &owner, &s.cart(None, lines));
    refused!(quote(&s, vec![]), OpsError::Invalid { field: "lines", .. });
    refused!(
        quote(&s, vec![item("missing", "1")]),
        OpsError::NotFound("product unit")
    );
    refused!(
        quote(&s, vec![item(&unpriced_piece, "1")]),
        OpsError::Invalid {
            field: "unitPrice",
            ..
        }
    );
    refused!(
        quote(&s, vec![item(&s.piece, "1"), item(&s.piece, "2")]),
        OpsError::Invalid { field: "lines", .. }
    );
    for bad in ["0", "", "-1", "1.5", "x"] {
        refused!(
            quote(&s, vec![item(&s.piece, bad)]),
            OpsError::Invalid {
                field: "quantity",
                ..
            }
        );
    }
    catalog::set_product_unit_use(&mut s.w.db, &owner, &s.piece, false, true).unwrap();
    refused!(
        quote(&s, vec![item(&s.piece, "1")]),
        OpsError::Invalid {
            field: "productUnitId",
            ..
        }
    );
    let version = catalog::get_product(&s.w.db, &owner, &unpriced)
        .unwrap()
        .product
        .version;
    catalog::set_product_active(&mut s.w.db, &owner, &unpriced, version, false).unwrap();
    refused!(
        quote(&s, vec![item(&unpriced_piece, "1")]),
        OpsError::Conflict(_)
    );
    let mut elsewhere = s.cart(None, vec![item(&s.carton, "1")]);
    elsewhere.location_id = "missing".into();
    refused!(
        s.post("sale-000001", elsewhere, "20000", Some("20000")),
        OpsError::NotFound("location")
    );
    refused!(
        s.post(
            "sale-000002",
            s.cart(Some("missing"), vec![item(&s.carton, "1")]),
            "20000",
            None
        ),
        OpsError::NotFound("customer")
    );
}

#[test]
fn credit_needs_permission_from_the_owner_and_respects_the_limit() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = customers::create_customer(
        &mut s.w.db,
        &owner,
        &CustomerInput {
            name: "Juma".into(),
            phone: Some("0700".into()),
            note: None,
        },
    )
    .unwrap();
    refused!(
        customers::create_customer(
            &mut s.w.db,
            &owner,
            &CustomerInput {
                name: "juma".into(),
                phone: Some("0700".into()),
                note: None
            }
        ),
        OpsError::Conflict(_)
    );
    let cart = |s: &Shop, n: &str| s.cart(Some(&juma.id), vec![item(&s.carton, n)]);
    refused!(
        s.post("sale-000001", cart(&s, "1"), "20000", None),
        OpsError::Conflict(_)
    );
    s.post("sale-000002", cart(&s, "1"), "20000", Some("20000"))
        .unwrap();
    let set = customers::configure_credit(
        &mut s.w.db,
        &owner,
        &juma.id,
        juma.version,
        true,
        Some("50,000"),
    )
    .unwrap();
    assert_eq!(set.credit_limit.as_deref(), Some("50,000"));
    s.post("sale-000003", cart(&s, "2"), "40000", None).unwrap();
    refused!(
        s.post("sale-000004", cart(&s, "1"), "20000", None),
        OpsError::Conflict(_)
    );
    s.post("sale-000005", cart(&s, "1"), "20000", Some("10000"))
        .unwrap();
    assert_eq!(s.owes(&juma.id).0, "50,000");
    let off =
        customers::set_customer_active(&mut s.w.db, &owner, &juma.id, set.version, false).unwrap();
    refused!(
        s.post("sale-000006", cart(&s, "1"), "20000", Some("20000")),
        OpsError::Conflict(_)
    );
    s.pay("pay-000001", &off.id, "50000").unwrap();
    s.reconcile();
}

#[test]
fn drafts_are_editable_hold_no_stock_and_post_once() {
    let mut s = shop();
    let owner = s.owner.clone();
    let cart = s.cart(None, vec![item(&s.carton, "1")]);
    let draft = sales::save_draft(&mut s.w.db, &owner, "draft-000001", None, &cart).unwrap();
    assert_eq!(
        (
            draft.summary.status.as_str(),
            draft.summary.number.as_deref(),
            s.stock().as_str()
        ),
        ("draft", None, "480")
    );
    let at = |sale: &Sale| DraftRef {
        id: sale.summary.id.clone(),
        version: sale.summary.version,
    };
    let changed = s.cart(None, vec![item(&s.carton, "2")]);
    let edited = sales::save_draft(
        &mut s.w.db,
        &owner,
        "draft-000002",
        Some(&at(&draft)),
        &changed,
    )
    .unwrap();
    assert_eq!(
        (
            edited.summary.id == draft.summary.id,
            edited.summary.total.as_str()
        ),
        (true, "40,000")
    );
    refused!(
        sales::save_draft(
            &mut s.w.db,
            &owner,
            "draft-000003",
            Some(&at(&draft)),
            &cart
        ),
        OpsError::Conflict(_)
    );

    let post = |reference: DraftRef, total: &str| PostSaleInput {
        draft: Some(reference),
        sale: None,
        expected_total: total.into(),
        use_credit: None,
        payment: Some(SalePayment {
            amount: total.into(),
            tender: cash(),
        }),
    };
    // The price moves while the draft waits: the customer must see the new total.
    let owner_pricing = context::my_permissions(&s.w.db, &owner).unwrap().today;
    pricing::set_price(
        &mut s.w.db,
        &owner,
        "price-change-1",
        &PriceInput {
            product_unit_id: s.carton.clone(),
            min_quantity: None,
            unit_price: "21000".into(),
            valid_from: owner_pricing,
            valid_to: None,
        },
    )
    .unwrap();
    refused!(
        sales::post_sale(
            &mut s.w.db,
            &owner,
            "sale-000001",
            &post(at(&edited), "40000")
        ),
        OpsError::Conflict(_)
    );
    let input = post(at(&edited), "42000");
    let posted = sales::post_sale(&mut s.w.db, &owner, "sale-000002", &input).unwrap();
    let retried = sales::post_sale(&mut s.w.db, &owner, "sale-000002", &input).unwrap();
    assert_eq!(
        (posted.summary.id.clone(), s.stock().as_str()),
        (retried.summary.id, "432")
    );
    let stale = post(at(&posted), "42000");
    refused!(
        sales::post_sale(&mut s.w.db, &owner, "sale-000003", &stale),
        OpsError::Conflict(_)
    );
    refused!(
        sales::save_draft(
            &mut s.w.db,
            &owner,
            "draft-000004",
            Some(&at(&posted)),
            &cart
        ),
        OpsError::Conflict(_)
    );
    refused!(
        sales::discard_draft(&mut s.w.db, &owner, &at(&posted)),
        OpsError::Conflict(_)
    );

    let other = sales::save_draft(&mut s.w.db, &owner, "draft-000005", None, &cart).unwrap();
    assert_eq!(
        sales::discard_draft(&mut s.w.db, &owner, &at(&other))
            .unwrap()
            .summary
            .status,
        "discarded"
    );
    let found = |status: &str| {
        sales::list_sales(
            &s.w.db,
            &owner,
            &SaleFilter {
                status: Some(status.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .items
        .len()
    };
    assert_eq!(
        (found("draft"), found("posted"), found("discarded")),
        (0, 1, 1)
    );
    for sql in [
        "UPDATE sale SET note='x' WHERE status='posted'",
        "DELETE FROM sale",
        "UPDATE sale_line SET unit_price_minor=1",
        "DELETE FROM sale_line",
        "DELETE FROM payment",
        "UPDATE allocation SET amount_minor=1",
    ] {
        assert!(
            s.w.db.transaction(|tx| tx.execute(sql, [])).is_err(),
            "{sql}"
        );
    }
    s.reconcile();
}

// 11, 13, 14, 15: a full return.
#[test]
fn a_full_return_restores_stock_and_refunds_exactly_once() {
    let mut s = shop();
    let sale = s
        .post(
            "sale-000001",
            s.cart(None, vec![item(&s.carton, "3")]),
            "60000",
            Some("60000"),
        )
        .unwrap();
    assert_eq!(s.stock(), "408");
    // Retiring the carton later does not change what was sold or can come back.
    catalog::retire_product_unit(&mut s.w.db, &s.owner, &s.carton).unwrap();
    refused!(
        s.give_back("return-00001", &sale, "4", true),
        OpsError::Invalid {
            field: "quantity",
            ..
        }
    );
    refused!(
        s.give_back("return-00002", &sale, "3", false),
        OpsError::Invalid {
            field: "refund",
            ..
        }
    );
    let done = s.give_back("return-00003", &sale, "3", true).unwrap();
    let again = s.give_back("return-00003", &sale, "3", true).unwrap();
    assert_eq!(
        (done.id == again.id, done.total.as_str(), s.stock().as_str()),
        (true, "60,000", "480")
    );
    assert_eq!(done.refund.unwrap().number, "MAIN-RFD-000001");
    // A second form for the same goods finds nothing left to return.
    refused!(
        s.give_back("return-00004", &sale, "1", true),
        OpsError::Invalid {
            field: "quantity",
            ..
        }
    );
    let after = s.sale(&sale.summary.id);
    assert_eq!(
        (
            after.summary.return_state,
            after.summary.total.as_str(),
            after.can_return
        ),
        ("full", "60,000", false)
    );
    assert_eq!(after.lines[0].quantity, sale.lines[0].quantity);
    assert_eq!(
        s.w.count("SELECT count(*) FROM payment WHERE direction='out'"),
        1
    );
    // The database is the last line of defence.
    let extra = s.w.db.transaction(|tx| tx.execute(
        "INSERT INTO sale_return_line SELECT 'extra',business_id,return_id,sale_line_id,entered_qty,qty_base,'damaged','',0 FROM sale_return_line LIMIT 1", []));
    assert!(extra.is_err());
    s.reconcile();
}

// 12, 16: partial returns, rounding, debt and credit.
#[test]
fn partial_returns_add_up_and_settle_debt_before_giving_credit() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    // 3 pieces for 1,000 after a discount: thirds that do not divide evenly.
    let mut odd = item(&s.piece, "3");
    odd.discount = Some("2000".into());
    let sale = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![odd]),
            "1000",
            Some("500"),
        )
        .unwrap();
    let preview = returns::preview_return(
        &s.w.db,
        &owner,
        &back(&sale, "1", Disposition::Restock, false),
    )
    .unwrap();
    assert_eq!(
        (
            preview.total.as_str(),
            preview.reduces_debt.as_str(),
            preview.refundable.as_str()
        ),
        ("333.33", "333.33", "0")
    );
    refused!(
        s.give_back("return-00001", &sale, "1", true),
        OpsError::Invalid {
            field: "refund",
            ..
        }
    );
    let values: Vec<String> = (1..=3)
        .map(|n| {
            s.give_back(&format!("return-1000{n}"), &sale, "1", false)
                .unwrap()
                .total
        })
        .collect();
    assert_eq!(values, ["333.33", "333.34", "333.33"]);
    // 500 was owed and 500 paid: the debt is gone and 500 is credit.
    assert_eq!(s.owes(&juma), ("0".into(), "500".into(), "-500".into()));
    assert_eq!(s.stock(), "480");

    // The credit can pay for the next sale, or be refunded, but not both.
    let cart = s.cart(Some(&juma), vec![item(&s.piece, "2")]);
    let next = sales::post_sale(
        &mut s.w.db,
        &owner,
        "sale-000002",
        &PostSaleInput {
            draft: None,
            sale: Some(cart),
            expected_total: "2000".into(),
            use_credit: Some("200".into()),
            payment: None,
        },
    )
    .unwrap();
    assert_eq!(next.summary.outstanding, "1,800");
    let apply = ApplyCreditInput {
        sale_id: next.summary.id.clone(),
        amount: "100".into(),
    };
    assert_eq!(
        payments::apply_credit(&mut s.w.db, &owner, "apply-00001", &apply).unwrap(),
        "1,700"
    );
    assert_eq!(
        payments::apply_credit(&mut s.w.db, &owner, "apply-00001", &apply).unwrap(),
        "1,700"
    );
    let refund = |amount: &str| RefundCreditInput {
        customer_id: juma.clone(),
        branch_id: s.branch.clone(),
        amount: amount.into(),
        tender: cash(),
        reason: "Asked for it".into(),
    };
    let (too_much, rest) = (refund("201"), refund("200"));
    refused!(
        payments::refund_credit(&mut s.w.db, &owner, "refund-0001", &too_much),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    payments::refund_credit(&mut s.w.db, &owner, "refund-0002", &rest).unwrap();
    assert_eq!(s.owes(&juma), ("1,700".into(), "0".into(), "1,700".into()));
    s.reconcile();
}

#[test]
fn damaged_returns_are_credited_but_never_restocked() {
    let mut s = shop();
    let owner = s.owner.clone();
    let sale = s
        .post(
            "sale-000001",
            s.cart(None, vec![item(&s.carton, "2")]),
            "40000",
            Some("40000"),
        )
        .unwrap();
    let mut input = back(&sale, "12", Disposition::Damaged, true);
    input.lines[0].in_base_units = true;
    input.lines[0].note = Some("Broken bottles".into());
    let mut good = back(&sale, "1", Disposition::Restock, true).lines.remove(0);
    good.note = None;
    input.lines.push(good);
    let done = returns::post_return(&mut s.w.db, &owner, "return-00001", &input).unwrap();
    assert_eq!((done.total.as_str(), s.stock().as_str()), ("30,000", "456"));
    let after = s.sale(&sale.summary.id);
    assert_eq!(
        (
            after.lines[0].returnable.as_str(),
            after.lines[0].returnable_in_unit.as_deref()
        ),
        ("12", Some("0.5"))
    );
    let draft = s
        .draft_as(
            &owner,
            "draft-000001",
            None,
            s.cart(None, vec![item(&s.carton, "1")]),
        )
        .unwrap();
    refused!(
        returns::post_return(
            &mut s.w.db,
            &owner,
            "return-00002",
            &back(&draft, "1", Disposition::Restock, true)
        ),
        OpsError::Conflict(_)
    );
    let mut foreign = back(&sale, "1", Disposition::Restock, true);
    foreign.lines[0].sale_line_id = draft.lines[0].id.clone();
    refused!(
        returns::post_return(&mut s.w.db, &owner, "return-00003", &foreign),
        OpsError::NotFound("sale line")
    );
    s.reconcile();
}

/// Runs the same work on several connections to one file at the same moment.
fn race<T: Send + 'static>(
    s: &Shop,
    count: usize,
    work: impl Fn(&mut Database, usize) -> T + Send + Sync + 'static,
) -> Vec<T> {
    let (file, work, barrier) = (
        path(&s.w.dir),
        Arc::new(work),
        Arc::new(Barrier::new(count)),
    );
    let threads: Vec<_> = (0..count)
        .map(|n| {
            let (file, work, barrier) = (file.clone(), work.clone(), barrier.clone());
            std::thread::spawn(move || {
                let mut db = Database::open(&file, &KEY).unwrap();
                barrier.wait();
                work(&mut db, n)
            })
        })
        .collect();
    threads.into_iter().map(|t| t.join().unwrap()).collect()
}

// 17: eight buyers, stock for three.
#[test]
fn concurrent_sales_cannot_oversell() {
    let mut s = shop();
    let owner = s.owner.clone();
    let cart = s.cart(None, vec![item(&s.carton, "6")]);
    let actor = owner.clone();
    let results = race(&s, 8, move |db, n| {
        sales::post_sale(
            db,
            &actor,
            &format!("race-sale-{n}"),
            &PostSaleInput {
                draft: None,
                sale: Some(cart.clone()),
                expected_total: "120000".into(),
                use_credit: None,
                payment: Some(SalePayment {
                    amount: "120000".into(),
                    tender: cash(),
                }),
            },
        )
    });
    let sold = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(sold, 3, "{results:?}");
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Ok(_) | Err(OpsError::InsufficientStock(_)))),
        "{results:?}"
    );
    assert_eq!(s.stock(), "48");
    s.reconcile();
}

// 18: different payments racing for one debt, and one request sent many times.
#[test]
fn concurrent_payments_and_returns_cannot_corrupt_balances() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    let sale = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![item(&s.carton, "5")]),
            "100000",
            None,
        )
        .unwrap();
    let (actor, input) = (owner.clone(), s.payment(&juma, "30000"));
    let results = race(&s, 6, move |db, n| {
        payments::record_payment(db, &actor, &format!("race-pay-{n}"), &input)
    });
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        3,
        "{results:?}"
    );
    assert_eq!(s.owes(&juma).0, "10,000");

    let (actor, input) = (owner.clone(), s.payment(&juma, "10000"));
    let results = race(&s, 6, move |db, _| {
        payments::record_payment(db, &actor, "race-same-pay", &input).map(|p| p.id)
    });
    let first = results[0].as_ref().unwrap();
    assert!(results.iter().all(|r| r.as_ref().unwrap() == first));
    assert_eq!(
        (
            s.owes(&juma).0.as_str(),
            s.w.count("SELECT count(*) FROM payment")
        ),
        ("0", 4)
    );

    let (actor, input) = (owner.clone(), back(&sale, "2", Disposition::Restock, false));
    let results = race(&s, 5, move |db, n| {
        returns::post_return(db, &actor, &format!("race-return-{n}"), &input)
    });
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        2,
        "{results:?}"
    );
    assert_eq!(
        (s.owes(&juma).1.as_str(), s.stock().as_str()),
        ("80,000", "456")
    );
    s.reconcile();
}

// 19: branches and businesses.
#[test]
fn branches_and_businesses_are_isolated() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    let north = locations::create_branch(&mut s.w.db, &owner, "NORTH", "North")
        .unwrap()
        .id;
    let north_store = s.w.location(&north, "North store");
    stock::create_document(
        &mut s.w.db,
        &owner,
        "opening-north",
        &document(
            DocumentType::Opening,
            &north_store,
            vec![line(&s.carton, "5")],
        ),
    )
    .unwrap();
    let here = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    let mut cart = s.cart(Some(&juma), vec![item(&s.carton, "2")]);
    cart.location_id = north_store.clone();
    let there = s.post("sale-000002", cart.clone(), "40000", None).unwrap();
    assert_eq!(
        (
            s.stock().as_str(),
            s.w.on_hand(&north_store, &s.product).as_str()
        ),
        ("456", "72")
    );

    let manager = s.w.staff("north", "Store Manager", Some(&north));
    let seen = sales::list_sales(&s.w.db, &manager, &SaleFilter::default())
        .unwrap()
        .items;
    assert_eq!(
        seen.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        [there.summary.id.as_str()]
    );
    refused!(
        sales::get_sale(&s.w.db, &manager, &here.summary.id),
        OpsError::Denied { .. }
    );
    // They see what the customer owes at their own branch only.
    let customer = customers::get_customer(&s.w.db, &manager, &juma).unwrap();
    assert_eq!(
        (customer.owed.as_str(), s.owes(&juma).0.as_str()),
        ("40,000", "60,000")
    );
    assert_eq!(
        customers::customer_statement(&s.w.db, &manager, &juma, None, None)
            .unwrap()
            .closing_balance,
        "40,000"
    );
    refused!(
        s.post_as(
            &manager,
            "sale-000003",
            s.cart(None, vec![item(&s.carton, "1")]),
            "20000",
            Some("20000")
        ),
        OpsError::Denied { .. }
    );
    refused!(
        s.pay_as(&manager, "pay-000001", s.payment(&juma, "1000")),
        OpsError::Denied { .. }
    );
    refused!(
        returns::post_return(
            &mut s.w.db,
            &manager,
            "return-00001",
            &back(&here, "1", Disposition::Restock, false)
        ),
        OpsError::Denied { .. }
    );
    // A payment at one branch cannot settle another branch's sale.
    let mut input = s.payment(&juma, "20000");
    input.branch_id = north.clone();
    input.allocations = Some(vec![AllocationInput {
        sale_id: here.summary.id.clone(),
        amount: "20000".into(),
    }]);
    refused!(
        payments::record_payment(&mut s.w.db, &manager, "pay-000002", &input),
        OpsError::NotFound(_)
    );

    let boss = other_business(&mut s.w);
    assert!(
        sales::list_sales(&s.w.db, &boss, &SaleFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        customers::list_customers(&s.w.db, &boss, &CustomerFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    refused!(
        sales::get_sale(&s.w.db, &boss, &here.summary.id),
        OpsError::NotFound(_)
    );
    refused!(
        customers::get_customer(&s.w.db, &boss, &juma),
        OpsError::NotFound(_)
    );
    refused!(
        s.post_as(
            &boss,
            "sale-000004",
            s.cart(None, vec![item(&s.carton, "1")]),
            "20000",
            Some("20000")
        ),
        OpsError::NotFound(_)
    );
    refused!(
        s.pay_as(&boss, "pay-000003", s.payment(&juma, "1000")),
        OpsError::NotFound(_)
    );
    refused!(
        returns::post_return(
            &mut s.w.db,
            &boss,
            "return-00002",
            &back(&here, "1", Disposition::Restock, false)
        ),
        OpsError::NotFound(_)
    );
    s.reconcile();
}

fn other_business(w: &mut World) -> Actor {
    w.db.transaction(|tx| tx.execute_batch(
        "INSERT INTO business(id,name,created_at,updated_at) VALUES ('other','Other','x','x');
         INSERT INTO app_user(id,business_id,login,display_name,password_hash,created_at,updated_at) VALUES ('boss','other','boss','Boss','x','x','x');
         INSERT INTO branch(id,business_id,code,name,created_at,updated_at) VALUES ('ob','other','MAIN','Main','x','x');
         INSERT INTO device(id,business_id,branch_id,kind,number_prefix,created_at,updated_at) VALUES ('od','other','ob','hub','MAIN','x','x');
         UPDATE business SET owner_user_id='boss',status='active' WHERE id='other';",
    )).unwrap();
    Actor {
        business_id: "other".into(),
        user_id: "boss".into(),
        session_id: "s".into(),
        is_owner: true,
    }
}

// 20: who may do what.
#[test]
fn roles_split_selling_paying_and_refunding() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    let seller = s.w.staff("seller", "Seller", None);
    let cashier = s.w.staff("cashier", "Cashier", None);
    let clerk = s.w.staff("clerk", "Inventory Clerk", None);
    let manager = s.w.staff("manager", "Store Manager", None);

    refused!(
        sales::list_sales(&s.w.db, &clerk, &SaleFilter::default()),
        OpsError::Denied { .. }
    );
    refused!(
        customers::list_customers(&s.w.db, &clerk, &CustomerFilter::default()),
        OpsError::Denied { .. }
    );
    // A seller sells on credit, but does not take money or change prices.
    let credit_sale = s
        .post_as(
            &seller,
            "sale-000001",
            s.cart(Some(&juma), vec![item(&s.carton, "1")]),
            "20000",
            None,
        )
        .unwrap();
    refused!(
        s.post_as(
            &seller,
            "sale-000002",
            s.cart(None, vec![item(&s.carton, "1")]),
            "20000",
            Some("20000")
        ),
        OpsError::Denied { .. }
    );
    let mut cheap = item(&s.carton, "1");
    cheap.unit_price = Some("15000".into());
    let mut discounted = item(&s.carton, "1");
    discounted.discount = Some("1".into());
    for line in [cheap.clone(), discounted] {
        refused!(
            sales::quote_sale(&s.w.db, &seller, &s.cart(None, vec![line])),
            OpsError::Denied { .. }
        );
    }
    // Typing the set price is not a change.
    let mut same = item(&s.carton, "1");
    same.unit_price = Some("20,000".into());
    let draft = s
        .draft_as(&seller, "draft-000001", None, s.cart(None, vec![same]))
        .unwrap();
    assert!(!draft.lines[0].is_override && !draft.can_receive_payment);

    // The manager approves a price on the draft; the cashier completes it and takes the money.
    let at = |sale: &Sale| DraftRef {
        id: sale.summary.id.clone(),
        version: sale.summary.version,
    };
    let approved = s
        .draft_as(
            &manager,
            "draft-000002",
            Some(&at(&draft)),
            s.cart(None, vec![cheap.clone()]),
        )
        .unwrap();
    assert_eq!(
        approved.lines[0].override_by_name.as_deref(),
        Some("manager")
    );
    // The seller may keep the approved line, but not lower it further.
    let kept = s
        .draft_as(
            &seller,
            "draft-000003",
            Some(&at(&approved)),
            s.cart(None, vec![cheap.clone(), item(&s.piece, "1")]),
        )
        .unwrap();
    assert_eq!(kept.lines[0].override_by_name.as_deref(), Some("manager"));
    let same = s.cart(None, vec![cheap.clone()]);
    assert_eq!(
        sales::quote_draft(&s.w.db, &seller, Some(&kept.summary.id), &same)
            .unwrap()
            .total,
        "15,000"
    );
    refused!(
        sales::quote_sale(&s.w.db, &seller, &same),
        OpsError::Denied { .. }
    );
    cheap.unit_price = Some("14000".into());
    refused!(
        s.draft_as(
            &seller,
            "draft-000004",
            Some(&at(&kept)),
            s.cart(None, vec![cheap])
        ),
        OpsError::Denied { .. }
    );
    refused!(
        s.draft_as(
            &cashier,
            "draft-000005",
            None,
            s.cart(None, vec![item(&s.piece, "1")])
        ),
        OpsError::Denied { .. }
    );
    refused!(
        s.post_as(
            &cashier,
            "sale-000003",
            s.cart(None, vec![item(&s.piece, "1")]),
            "1000",
            Some("1000")
        ),
        OpsError::Denied { .. }
    );
    let sold = sales::post_sale(
        &mut s.w.db,
        &cashier,
        "sale-000004",
        &PostSaleInput {
            draft: Some(at(&kept)),
            sale: None,
            expected_total: "16000".into(),
            use_credit: None,
            payment: Some(SalePayment {
                amount: "16000".into(),
                tender: cash(),
            }),
        },
    )
    .unwrap();
    assert_eq!(
        (
            sold.summary.posted_by_name.as_deref(),
            sold.lines[0].list_price.as_deref()
        ),
        (Some("cashier"), Some("20,000"))
    );

    let cashier_pay = s.payment(&juma, "5000");
    let paid = payments::record_payment(&mut s.w.db, &cashier, "pay-000001", &cashier_pay).unwrap();
    refused!(
        payments::record_payment(&mut s.w.db, &seller, "pay-000002", &cashier_pay),
        OpsError::Denied { .. }
    );
    for actor in [&seller, &cashier] {
        refused!(
            returns::post_return(
                &mut s.w.db,
                actor,
                "return-00001",
                &back(&credit_sale, "1", Disposition::Restock, false)
            ),
            OpsError::Denied { .. }
        );
    }
    returns::post_return(
        &mut s.w.db,
        &manager,
        "return-00002",
        &back(&credit_sale, "0.5", Disposition::Restock, false),
    )
    .unwrap();
    for actor in [&seller, &cashier, &manager] {
        refused!(
            payments::reverse_payment(&mut s.w.db, actor, &paid.id, "x"),
            OpsError::Denied { .. }
        );
        let version = s.account(&juma).version;
        refused!(
            customers::configure_credit(&mut s.w.db, actor, &juma, version, true, None),
            OpsError::Denied { .. }
        );
    }
    // Return permission alone does not pay money out.
    s.w.db
        .transaction(|tx| {
            tx.execute(
                "DELETE FROM role_permission WHERE permission_code='refund.issue'",
                [],
            )
        })
        .unwrap();
    refused!(
        returns::post_return(
            &mut s.w.db,
            &manager,
            "return-00003",
            &back(&sold, "1", Disposition::Restock, true)
        ),
        OpsError::Denied { .. }
    );
    let denied = audit::search(
        &s.w.db,
        &owner,
        &AuditFilter {
            category: Some("denied".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        denied
            .events
            .iter()
            .any(|e| e.actor_name == "manager" && e.reason.as_deref() == Some("Record return"))
    );
    s.reconcile();
}

// 21: the audit trail.
#[test]
fn audit_history_matches_what_happened() {
    let mut s = shop();
    let owner = s.owner.clone();
    let juma = s.customer("Juma");
    let mut deal = item(&s.carton, "1");
    deal.discount = Some("500".into());
    let sale = s
        .post(
            "sale-000001",
            s.cart(Some(&juma), vec![deal]),
            "19500",
            Some("10000"),
        )
        .unwrap();
    let refused_sale = s.post(
        "sale-000002",
        s.cart(None, vec![item(&s.carton, "99")]),
        "1782000",
        Some("1782000"),
    );
    assert!(refused_sale.is_err());
    s.pay("pay-000001", &juma, "9500").unwrap();
    s.give_back("return-00001", &sale, "1", true).unwrap();
    let count = |action: &str| s.w.audit_count(action);
    assert_eq!(
        [
            count("customer.created"),
            count("customer.credit_changed"),
            count("sale.posted"),
            count("payment.received"),
            count("return.posted"),
            count("payment.refunded")
        ],
        [1, 1, 1, 2, 1, 1]
    );
    let find = |category: &str| {
        audit::search(
            &s.w.db,
            &owner,
            &AuditFilter {
                category: Some(category.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .events
    };
    let sold = &find("sales")[0];
    assert_eq!(
        (sold.entity_label.as_str(), sold.actor_name.as_str()),
        ("MAIN-SAL-000001", "Test Owner")
    );
    let after = sold.after.as_ref().unwrap();
    assert_eq!(
        (
            &after["lines"][0]["discount"],
            &after["lines"][0]["priceApprovedBy"]
        ),
        (&serde_json::json!("500"), &serde_json::json!("Test Owner"))
    );
    assert_eq!(find("payments").len(), 3);
    let returned = &find("returns")[0];
    assert_eq!(
        (returned.entity_label.as_str(), returned.reason.as_deref()),
        ("MAIN-RTN-000001", Some("Not needed"))
    );
    // The sale itself still says what was sold.
    let kept = s.sale(&sale.summary.id);
    assert_eq!(
        (
            kept.summary.total.as_str(),
            kept.summary.status.as_str(),
            kept.returns.len()
        ),
        ("19,500", "posted", 1)
    );
    let found = sales::list_sales(
        &s.w.db,
        &owner,
        &SaleFilter {
            search: Some("juma".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.items.len(), 1);
    let statement =
        customers::customer_statement(&s.w.db, &owner, &juma, Some("2999-01-01"), None).unwrap();
    assert_eq!(
        (statement.opening_balance.as_str(), statement.entries.len()),
        ("0", 0)
    );
    s.reconcile();
}
