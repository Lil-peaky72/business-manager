//! Suppliers, orders, deliveries, invoices, payments, credits and returns.

mod common;

use std::sync::{Arc, Barrier};

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::OpsError;
use business_manager_operations::audit::{self, AuditFilter};
use business_manager_operations::payables::{
    self, CreditInput, Invoice, InvoiceInput, InvoiceLineInput, InvoiceShare, SupplierPayment,
    SupplierPaymentInput, SupplierRefundInput, SupplierReturn, SupplierReturnInput,
    SupplierReturnLineInput,
};
use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::purchasing::{
    self, Order, OrderInput, OrderLineInput, PurchaseFilter, Receipt, ReceiptInput,
    ReceiptLineInput, RecordRef,
};
use business_manager_operations::stock::{self, MovementFilter};
use business_manager_operations::suppliers::{self, ContactInput, SupplierInput};
use business_manager_operations::{insight, locations};
use common::*;

struct Yard {
    w: World,
    owner: Actor,
    branch: String,
    store: String,
    supplier: String,
    product: String,
    piece: String,
    carton: String,
}

fn yard() -> Yard {
    let mut w = world();
    let owner = w.owner.clone();
    let (product, piece, carton) = w.product("RICE");
    let branch = w.main_branch();
    let store = w.location(&branch, "Store");
    let supplier = suppliers::create_supplier(
        &mut w.db,
        &owner,
        &SupplierInput {
            name: "Mbeya Mills".into(),
            payment_terms_days: Some(30),
            payment_details: Some("CRDB 0150".into()),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    w.fund(&branch, "1000000");
    Yard {
        w,
        owner,
        branch,
        store,
        supplier,
        product,
        piece,
        carton,
    }
}

fn cash() -> Tender {
    Tender {
        method: Method::Cash,
        reference: None,
        account_id: None,
        allow_repeated_reference: false,
    }
}

fn at(order: &Order) -> RecordRef {
    RecordRef {
        id: order.id.clone(),
        version: order.version,
    }
}

fn arrived(order_line: &str, quantity: &str) -> ReceiptLineInput {
    ReceiptLineInput {
        order_line_id: Some(order_line.into()),
        product_unit_id: None,
        quantity: quantity.into(),
        damaged: None,
        unit_cost: None,
        difference_note: None,
    }
}

impl Yard {
    fn order_input(&self, cartons: &str, cost: &str) -> OrderInput {
        OrderInput {
            supplier_id: self.supplier.clone(),
            location_id: self.store.clone(),
            expected_date: None,
            note: None,
            lines: vec![OrderLineInput {
                product_unit_id: self.carton.clone(),
                quantity: cartons.into(),
                unit_cost: cost.into(),
            }],
        }
    }

    fn approved_order(&mut self, request: &str, cartons: &str, cost: &str) -> Order {
        let input = self.order_input(cartons, cost);
        let draft =
            purchasing::save_order(&mut self.w.db, &self.owner, request, None, &input).unwrap();
        purchasing::approve_order(&mut self.w.db, &self.owner, &at(&draft)).unwrap()
    }

    fn receive(
        &mut self,
        request: &str,
        order: &Order,
        lines: Vec<ReceiptLineInput>,
    ) -> Result<Receipt, OpsError> {
        let owner = self.owner.clone();
        self.receive_as(&owner, request, order, lines)
    }

    fn receive_as(
        &mut self,
        actor: &Actor,
        request: &str,
        order: &Order,
        lines: Vec<ReceiptLineInput>,
    ) -> Result<Receipt, OpsError> {
        purchasing::receive_goods(
            &mut self.w.db,
            actor,
            request,
            &ReceiptInput {
                order_id: Some(order.id.clone()),
                supplier_id: None,
                location_id: None,
                supplier_reference: Some("DN-1".into()),
                note: None,
                lines,
            },
        )
    }

    /// A delivery without an order: cartons at 24,000 each.
    fn delivered(&mut self, request: &str, cartons: &str) -> Receipt {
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
                    product_unit_id: Some(self.carton.clone()),
                    quantity: cartons.into(),
                    damaged: None,
                    unit_cost: Some("24000".into()),
                    difference_note: None,
                }],
            },
        )
        .unwrap()
    }

    fn bill(&self, receipt: &Receipt, cartons: &str, amount: &str, date: &str) -> InvoiceInput {
        InvoiceInput {
            supplier_id: self.supplier.clone(),
            branch_id: self.branch.clone(),
            supplier_reference: None,
            invoice_date: date.into(),
            due_date: None,
            note: None,
            total: amount.into(),
            lines: vec![InvoiceLineInput {
                receipt_line_id: Some(receipt.lines[0].id.clone()),
                quantity: Some(cartons.into()),
                in_base_units: false,
                description: None,
                amount: amount.into(),
            }],
            allow_repeated_reference: false,
        }
    }

    fn invoice(&mut self, request: &str, input: &InvoiceInput) -> Result<Invoice, OpsError> {
        payables::record_invoice(&mut self.w.db, &self.owner, request, input)
    }

    fn pay(&mut self, request: &str, amount: &str) -> Result<SupplierPayment, OpsError> {
        let input = self.payment(amount);
        payables::pay_supplier(&mut self.w.db, &self.owner, request, &input)
    }

    fn payment(&self, amount: &str) -> SupplierPaymentInput {
        SupplierPaymentInput {
            supplier_id: self.supplier.clone(),
            branch_id: self.branch.clone(),
            amount: amount.into(),
            tender: cash(),
            note: None,
            allocations: None,
        }
    }

    fn send_back(
        &mut self,
        request: &str,
        receipt: &Receipt,
        cartons: &str,
    ) -> Result<SupplierReturn, OpsError> {
        payables::return_to_supplier(
            &mut self.w.db,
            &self.owner,
            request,
            &SupplierReturnInput {
                receipt_id: receipt.id.clone(),
                reason: "Wet bags".into(),
                lines: vec![SupplierReturnLineInput {
                    receipt_line_id: receipt.lines[0].id.clone(),
                    quantity: cartons.into(),
                    in_base_units: false,
                }],
            },
        )
    }

    /// `(owed, credit, balance)`, after checking that the statement agrees.
    fn account(&self) -> (String, String, String) {
        let s = suppliers::get_supplier(&self.w.db, &self.owner, &self.supplier).unwrap();
        let statement =
            suppliers::supplier_statement(&self.w.db, &self.owner, &self.supplier, None, None)
                .unwrap();
        assert_eq!(statement.closing_balance, s.balance);
        (s.owed, s.credit, s.balance)
    }

    fn invoice_now(&self, id: &str) -> Invoice {
        payables::get_invoice(&self.w.db, &self.owner, id).unwrap()
    }
}

fn three(a: &str, b: &str, c: &str) -> (String, String, String) {
    (a.into(), b.into(), c.into())
}

#[test]
fn an_order_is_received_in_parts_and_creates_no_debt() {
    let mut y = yard();
    let order = y.approved_order("order-00001", "10", "24000");
    assert_eq!(
        (order.status.as_str(), order.received_state.as_str()),
        ("approved", "none")
    );
    assert_eq!(order.total.as_deref(), Some("240,000"));
    assert_eq!(y.w.on_hand(&y.store, &y.product), "0");
    let line = order.lines[0].id.clone();

    let first = y
        .receive("receipt-0001", &order, vec![arrived(&line, "4")])
        .unwrap();
    // A double click returns the same delivery.
    let again = y
        .receive("receipt-0001", &order, vec![arrived(&line, "4")])
        .unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(first.lines[0].unit_cost.as_deref(), Some("24,000"));
    assert_eq!(y.w.on_hand(&y.store, &y.product), "96");
    let now = purchasing::get_order(&y.w.db, &y.owner, &order.id).unwrap();
    assert_eq!(now.received_state, "partial");
    assert_eq!(now.lines[0].remaining_in_unit.as_deref(), Some("6"));

    // Damage and extra goods need an explanation, and damage never becomes stock.
    let damaged = |note: Option<&str>| ReceiptLineInput {
        damaged: Some("1".into()),
        difference_note: note.map(str::to_owned),
        ..arrived(&line, "5")
    };
    refused!(
        y.receive("receipt-0002", &order, vec![damaged(None)]),
        OpsError::Invalid {
            field: "differenceNote",
            ..
        }
    );
    y.receive("receipt-0003", &order, vec![damaged(Some("One bag torn"))])
        .unwrap();
    assert_eq!(y.w.on_hand(&y.store, &y.product), "216");
    let now = purchasing::get_order(&y.w.db, &y.owner, &order.id).unwrap();
    assert_eq!(now.received_state, "full");
    refused!(
        y.receive("receipt-0004", &order, vec![arrived(&line, "1")]),
        OpsError::Invalid {
            field: "differenceNote",
            ..
        }
    );
    y.receive(
        "receipt-0005",
        &order,
        vec![ReceiptLineInput {
            difference_note: Some("Supplier sent one free".into()),
            ..arrived(&line, "1")
        }],
    )
    .unwrap();
    assert_eq!(y.w.on_hand(&y.store, &y.product), "240");

    // Nothing is owed until the supplier charges for it.
    assert_eq!(y.account(), three("0", "0", "0"));
    let movements = stock::list_movements(&y.w.db, &y.owner, &MovementFilter::default()).unwrap();
    assert_eq!(movements.items[0].source_number, "MAIN-GRN-000003");
    y.w.assert_ledger_sound();
}

#[test]
fn orders_are_edited_as_drafts_and_approved_by_someone_else() {
    let mut y = yard();
    let manager = y.w.staff("mary", "Store Manager", None);
    let input = y.order_input("2", "24000");
    let draft = purchasing::save_order(&mut y.w.db, &manager, "order-00001", None, &input).unwrap();
    refused!(
        y.receive(
            "receipt-0001",
            &draft,
            vec![arrived(&draft.lines[0].id, "1")]
        ),
        OpsError::Conflict(_)
    );
    let (three_cartons, four_cartons) = (y.order_input("3", "25000"), y.order_input("4", "1"));
    let edited = purchasing::save_order(
        &mut y.w.db,
        &manager,
        "order-00002",
        Some(&at(&draft)),
        &three_cartons,
    )
    .unwrap();
    assert_eq!(
        (edited.version, edited.total.as_deref()),
        (2, Some("75,000"))
    );
    refused!(
        purchasing::save_order(
            &mut y.w.db,
            &manager,
            "order-00003",
            Some(&at(&draft)),
            &four_cartons,
        ),
        OpsError::Conflict(_)
    );
    refused!(
        purchasing::approve_order(&mut y.w.db, &manager, &at(&edited)),
        OpsError::Denied { .. }
    );
    // Even with the permission, nobody but the owner approves their own order.
    y.w.db
        .transaction(|tx| {
            tx.execute(
                "INSERT INTO role_permission SELECT business_id,id,'purchase.approve' FROM role WHERE name='Store Manager'",
                [],
            )
        })
        .unwrap();
    refused!(
        purchasing::approve_order(&mut y.w.db, &manager, &at(&edited)),
        OpsError::Denied { .. }
    );
    let approved = purchasing::approve_order(&mut y.w.db, &y.owner, &at(&edited)).unwrap();
    refused!(
        purchasing::save_order(
            &mut y.w.db,
            &manager,
            "order-00004",
            Some(&at(&approved)),
            &input
        ),
        OpsError::Conflict(_)
    );
    // Nothing arrived, so ending it cancels it.
    let ended =
        purchasing::end_order(&mut y.w.db, &manager, &at(&approved), "Supplier closed").unwrap();
    assert_eq!(ended.status, "cancelled");
    assert!(
        y.w.db
            .transaction(|tx| tx.execute("UPDATE purchase_order SET note='x'", []))
            .is_err()
    );

    let partly = y.approved_order("order-00005", "2", "1000");
    y.receive(
        "receipt-0002",
        &partly,
        vec![arrived(&partly.lines[0].id, "1")],
    )
    .unwrap();
    let closed = purchasing::end_order(
        &mut y.w.db,
        &y.owner,
        &RecordRef {
            id: partly.id.clone(),
            version: partly.version,
        },
        "Rest not needed",
    )
    .unwrap();
    assert_eq!(closed.status, "closed");
    refused!(
        y.receive(
            "receipt-0003",
            &partly,
            vec![arrived(&partly.lines[0].id, "1")]
        ),
        OpsError::Conflict(_)
    );
    y.w.assert_ledger_sound();
}

#[test]
fn invoices_match_deliveries_and_are_paid_off_in_parts() {
    let mut y = yard();
    let receipt = y.delivered("receipt-0001", "10");
    let mut first = y.bill(&receipt, "6", "144000", "2026-11-01");
    first.supplier_reference = Some("INV-77".into());
    let one = y.invoice("invoice-0001", &first).unwrap();
    assert_eq!(y.invoice("invoice-0001", &first).unwrap().id, one.id);
    assert_eq!(one.due_date.as_deref(), Some("2026-12-01"));
    assert_eq!(one.lines[0].expected_amount.as_deref(), Some("144,000"));
    refused!(y.invoice("invoice-0002", &first), OpsError::Conflict(_));

    // Only what was delivered can be invoiced, and the paper's total must match.
    let too_much = y.bill(&receipt, "5", "120000", "2026-11-02");
    refused!(
        y.invoice("invoice-0003", &too_much),
        OpsError::Invalid {
            field: "quantity",
            ..
        }
    );
    let mut wrong_total = y.bill(&receipt, "4", "96000", "2026-11-02");
    wrong_total.total = "100000".into();
    refused!(
        y.invoice("invoice-0004", &wrong_total),
        OpsError::Invalid { field: "total", .. }
    );
    let mut second = y.bill(&receipt, "4", "100000", "2026-10-01");
    second.total = "110000".into();
    second.lines.push(InvoiceLineInput {
        receipt_line_id: None,
        quantity: None,
        in_base_units: false,
        description: Some("Transport".into()),
        amount: "10000".into(),
    });
    let two = y.invoice("invoice-0005", &second).unwrap();
    assert!(two.is_overdue);
    assert_eq!(two.lines[0].expected_amount.as_deref(), Some("96,000"));
    assert_eq!(y.account(), three("254,000", "0", "254,000"));

    // The earliest due is settled first.
    let paid = y.pay("payment-0001", "150000").unwrap();
    assert_eq!(y.pay("payment-0001", "150000").unwrap().id, paid.id);
    assert_eq!(
        paid.allocations
            .iter()
            .map(|a| (a.invoice_number.as_str(), a.amount.as_str()))
            .collect::<Vec<_>>(),
        [
            ("MAIN-BIL-000002", "110,000"),
            ("MAIN-BIL-000001", "40,000")
        ]
    );
    assert_eq!(y.invoice_now(&one.id).payment_state, "part_paid");
    refused!(
        y.pay("payment-0002", "104000.01"),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    refused!(
        payables::reverse_invoice(&mut y.w.db, &y.owner, &one.id, "Wrong"),
        OpsError::Conflict(_)
    );
    let reversed =
        payables::reverse_supplier_payment(&mut y.w.db, &y.owner, &paid.id, "Bounced").unwrap();
    assert!(reversed.is_reversed);
    refused!(
        payables::reverse_supplier_payment(&mut y.w.db, &y.owner, &paid.id, "Again"),
        OpsError::Conflict(_)
    );
    assert_eq!(y.account(), three("254,000", "0", "254,000"));
    let gone = payables::reverse_invoice(&mut y.w.db, &y.owner, &two.id, "Typed twice").unwrap();
    assert_eq!(gone.payment_state, "reversed");
    assert_eq!(y.account(), three("144,000", "0", "144,000"));
    // The delivery can be invoiced again, correctly this time.
    let fixed = y.bill(&receipt, "4", "96000", "2026-11-02");
    y.invoice("invoice-0006", &fixed).unwrap();
    y.pay("payment-0003", "240000").unwrap();
    assert_eq!(y.account(), three("0", "0", "0"));
    y.w.assert_ledger_sound();
}

#[test]
fn returned_goods_give_credit_only_for_what_was_invoiced() {
    let mut y = yard();
    let receipt = y.delivered("receipt-0001", "10");
    let bill = y.bill(&receipt, "7", "168000", "2026-12-01");
    let invoice = y.invoice("invoice-0001", &bill).unwrap();
    // Three cartons were never charged for, so they earn nothing.
    let first = y.send_back("return-00001", &receipt, "4").unwrap();
    assert_eq!(
        (
            first.lines[0].not_invoiced.as_str(),
            first.credit_total.as_str()
        ),
        ("72", "24,000")
    );
    assert_eq!(y.w.on_hand(&y.store, &y.product), "144");
    assert_eq!(y.account(), three("144,000", "0", "144,000"));
    refused!(
        y.invoice(
            "invoice-0002",
            &y.bill(&receipt, "1", "24000", "2026-12-01")
        ),
        OpsError::Invalid {
            field: "quantity",
            ..
        }
    );
    refused!(
        payables::reverse_invoice(&mut y.w.db, &y.owner, &invoice.id, "Oops"),
        OpsError::Conflict(_)
    );

    y.pay("payment-0001", "144000").unwrap();
    let second = y.send_back("return-00002", &receipt, "2").unwrap();
    assert_eq!(second.credit_total, "48,000");
    assert_eq!(y.account(), three("0", "48,000", "-48,000"));
    refused!(
        y.send_back("return-00003", &receipt, "5"),
        OpsError::Invalid {
            field: "quantity",
            ..
        }
    );

    // The credit pays part of the next invoice and the rest comes back as money.
    let next = y.delivered("receipt-0002", "1");
    let bill = y.bill(&next, "1", "30000", "2026-12-02");
    let invoice = y.invoice("invoice-0003", &bill).unwrap();
    let settled = payables::apply_supplier_credit(
        &mut y.w.db,
        &y.owner,
        "credit-00001",
        &InvoiceShare {
            invoice_id: invoice.id.clone(),
            amount: "30000".into(),
        },
    )
    .unwrap();
    assert_eq!(settled.payment_state, "paid");
    let refund = |amount: &str| SupplierRefundInput {
        supplier_id: y.supplier.clone(),
        branch_id: y.branch.clone(),
        amount: amount.into(),
        tender: cash(),
        reason: "Paid back".into(),
    };
    let (too_much, rest) = (refund("18001"), refund("18000"));
    refused!(
        payables::receive_supplier_refund(&mut y.w.db, &y.owner, "refund-00001", &too_much),
        OpsError::Invalid {
            field: "amount",
            ..
        }
    );
    let back =
        payables::receive_supplier_refund(&mut y.w.db, &y.owner, "refund-00002", &rest).unwrap();
    assert_eq!(back.number, "MAIN-SRF-000001");
    assert_eq!(y.account(), three("0", "0", "0"));
    y.w.assert_ledger_sound();
}

#[test]
fn an_agreed_correction_is_a_credit_not_an_edit() {
    let mut y = yard();
    let receipt = y.delivered("receipt-0001", "2");
    let invoice = y
        .invoice(
            "invoice-0001",
            &y.bill(&receipt, "2", "50000", "2026-12-01"),
        )
        .unwrap();
    let credit = payables::record_supplier_credit(
        &mut y.w.db,
        &y.owner,
        "credit-00001",
        &CreditInput {
            supplier_id: y.supplier.clone(),
            branch_id: y.branch.clone(),
            amount: "2000".into(),
            supplier_reference: Some("CN-1".into()),
            reason: "Price corrected".into(),
        },
    )
    .unwrap();
    assert_eq!(credit.available, "2,000");
    assert_eq!(y.account(), three("50,000", "2,000", "48,000"));
    assert!(
        y.w.db
            .transaction(|tx| tx.execute("UPDATE supplier_invoice SET total_minor=1", []))
            .is_err()
    );
    assert_eq!(y.invoice_now(&invoice.id).total, "50,000");
    y.w.assert_ledger_sound();
}

#[test]
fn a_failure_part_way_leaves_nothing_behind() {
    let mut y = yard();
    let receipt = y.delivered("receipt-0001", "2");
    // Someone took the stock, so it cannot go back or be reversed.
    let count = |y: &Yard| y.w.count("SELECT count(*) FROM stock_movement");
    let actor = y.owner.clone();
    stock::create_document(
        &mut y.w.db,
        &actor,
        "adjust-00001",
        &business_manager_operations::stock::DocumentInput {
            post_now: true,
            ..document(
                stock::DocumentType::Adjustment,
                &y.store,
                vec![adjust(&y.piece, "40", "decrease")],
            )
        },
    )
    .unwrap();
    let before = count(&y);
    refused!(
        y.send_back("return-00001", &receipt, "1"),
        OpsError::InsufficientStock(_)
    );
    refused!(
        purchasing::reverse_receipt(&mut y.w.db, &y.owner, &receipt.id, "Mistake"),
        OpsError::InsufficientStock(_)
    );
    assert_eq!(count(&y), before);
    for table in [
        "supplier_return",
        "supplier_return_line",
        "goods_receipt_reversal",
    ] {
        assert_eq!(
            y.w.count(&format!("SELECT count(*) FROM {table}")),
            0,
            "{table}"
        );
    }
    let second = y.delivered("receipt-0002", "1");
    let undone = purchasing::reverse_receipt(&mut y.w.db, &y.owner, &second.id, "Mistake").unwrap();
    assert!(undone.is_reversed);
    refused!(
        y.invoice("invoice-0001", &y.bill(&second, "1", "24000", "2026-12-01")),
        OpsError::NotFound(_)
    );
    y.w.assert_ledger_sound();
}

#[test]
fn staff_are_limited_by_role_branch_and_cost() {
    let mut y = yard();
    let second = locations::create_branch(&mut y.w.db, &y.owner, "TWO", "Second")
        .unwrap()
        .id;
    let clerk =
        y.w.staff("juma", "Inventory Clerk", Some(&y.branch.clone()));
    let away = y.w.staff("asha", "Store Manager", Some(&second));
    let seller = y.w.staff("sam", "Seller", None);
    let order = y.approved_order("order-00001", "2", "24000");

    let seen = purchasing::get_order(&y.w.db, &clerk, &order.id).unwrap();
    assert!(seen.total.is_none() && seen.lines[0].unit_cost.is_none());
    let receipt = y
        .receive_as(
            &clerk,
            "receipt-0001",
            &order,
            vec![arrived(&order.lines[0].id, "2")],
        )
        .unwrap();
    assert!(receipt.lines[0].unit_cost.is_none());
    refused!(
        purchasing::receive_goods(
            &mut y.w.db,
            &clerk,
            "receipt-0002",
            &ReceiptInput {
                order_id: None,
                supplier_id: Some(y.supplier.clone()),
                location_id: Some(y.store.clone()),
                supplier_reference: None,
                note: None,
                lines: vec![ReceiptLineInput {
                    order_line_id: None,
                    product_unit_id: Some(y.carton.clone()),
                    quantity: "1".into(),
                    damaged: None,
                    unit_cost: Some("1".into()),
                    difference_note: None,
                }],
            }
        ),
        OpsError::Denied { .. }
    );
    let bill = y.bill(&receipt, "2", "48000", "2026-12-01");
    refused!(
        payables::record_invoice(&mut y.w.db, &clerk, "invoice-0001", &bill),
        OpsError::Denied { .. }
    );
    refused!(
        payables::record_invoice(&mut y.w.db, &away, "invoice-0002", &bill),
        OpsError::Denied { .. }
    );
    y.invoice("invoice-0003", &bill).unwrap();
    let pay = y.payment("1");
    refused!(
        payables::pay_supplier(&mut y.w.db, &away, "payment-0001", &pay),
        OpsError::Denied { .. }
    );
    refused!(
        purchasing::get_order(&y.w.db, &away, &order.id),
        OpsError::Denied { .. }
    );
    assert!(
        purchasing::list_orders(&y.w.db, &away, &PurchaseFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    // Another branch's debts are not shown, and bank details only to those who pay.
    let seen = suppliers::get_supplier(&y.w.db, &away, &y.supplier).unwrap();
    assert_eq!(seen.owed, "0");
    let seen = suppliers::get_supplier(&y.w.db, &clerk, &y.supplier).unwrap();
    assert_eq!(
        (seen.owed.as_str(), seen.payment_details.as_str()),
        ("48,000", "")
    );
    refused!(
        suppliers::get_supplier(&y.w.db, &seller, &y.supplier),
        OpsError::Denied { .. }
    );
    assert!(y.w.audit_count("access.denied") >= 4);
    y.w.assert_ledger_sound();
}

#[test]
fn suppliers_keep_contacts_and_history() {
    let mut y = yard();
    let s = suppliers::get_supplier(&y.w.db, &y.owner, &y.supplier).unwrap();
    let contact = ContactInput {
        name: "Neema".into(),
        phone: Some("0754".into()),
        ..Default::default()
    };
    let s = suppliers::save_supplier_contact(&mut y.w.db, &y.owner, &s.id, None, &contact).unwrap();
    let c = s.contacts[0].clone();
    let s = suppliers::save_supplier_contact(
        &mut y.w.db,
        &y.owner,
        &s.id,
        Some((&c.id, c.version)),
        &ContactInput {
            is_active: Some(false),
            ..contact.clone()
        },
    )
    .unwrap();
    assert!(!s.contacts[0].is_active);
    refused!(
        suppliers::save_supplier_contact(
            &mut y.w.db,
            &y.owner,
            &s.id,
            Some((&c.id, c.version)),
            &contact
        ),
        OpsError::Conflict(_)
    );
    let off =
        suppliers::set_supplier_active(&mut y.w.db, &y.owner, &s.id, s.version, false).unwrap();
    assert!(!off.is_active);
    let input = y.order_input("1", "1");
    refused!(
        purchasing::save_order(&mut y.w.db, &y.owner, "order-00001", None, &input),
        OpsError::Conflict(_)
    );
    refused!(
        suppliers::create_supplier(
            &mut y.w.db,
            &y.owner,
            &SupplierInput {
                name: "MBEYA mills".into(),
                ..Default::default()
            }
        ),
        OpsError::Conflict(_)
    );
    let events = audit::search(
        &y.w.db,
        &y.owner,
        &AuditFilter {
            category: Some("suppliers".into()),
            ..Default::default()
        },
    )
    .unwrap()
    .events;
    assert_eq!(events.len(), 4);
    assert!(events.iter().all(|e| e.entity_label == "Mbeya Mills"));
    assert_eq!(
        insight::system_health(&y.w.db, &y.owner).unwrap().percent,
        "100"
    );
}

type Work = dyn Fn(&mut Database, usize) -> bool + Send + Sync;

/// Several computers' worth of clicks at once: never more received, invoiced or
/// paid than is there.
#[test]
fn concurrent_deliveries_and_payments_stay_within_limits() {
    let mut y = yard();
    let receipt = y.delivered("receipt-0001", "3");
    let bill = y.bill(&receipt, "2", "48000", "2026-12-01");
    let file = path(&y.w.dir);
    let count = 6;
    let run = |work: Arc<Work>| -> usize {
        let barrier = Arc::new(Barrier::new(count));
        let threads: Vec<_> = (0..count)
            .map(|n| {
                let (file, work, barrier) = (file.clone(), work.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let mut db = Database::open(file, &KEY).unwrap();
                    barrier.wait();
                    work(&mut db, n)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|t| usize::from(t.join().unwrap()))
            .sum()
    };
    let owner = y.owner.clone();
    let actor = owner.clone();
    let posted = run(Arc::new(move |db, n| {
        payables::record_invoice(db, &actor, &format!("invoice-1{n:03}"), &bill).is_ok()
    }));
    assert_eq!(
        posted, 1,
        "three cartons can be invoiced two at a time only once"
    );
    let (actor, pay) = (owner.clone(), y.payment("30000"));
    let paid = run(Arc::new(move |db, n| {
        payables::pay_supplier(db, &actor, &format!("payment-1{n:03}"), &pay).is_ok()
    }));
    assert_eq!(paid, 1, "48,000 is owed, so 30,000 fits once");
    assert_eq!(y.account(), three("18,000", "0", "18,000"));
    y.w.assert_ledger_sound();
}
