//! Accounts, the cash ledger, expenses, transfers, shifts and counts.

mod common;

use std::sync::{Arc, Barrier};

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_operations::money::{
    self, AccountInput, CountInput, MoneyFilter, MoneyRecord, RecordInput, RecordType,
};
use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::returns::{self, Disposition, ReturnInput, ReturnLineInput};
use business_manager_operations::sales::{
    self, PostSaleInput, Sale, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::stock::{self, DocumentType};
use business_manager_operations::{
    OpsError, audit, context, customers, insight, locations, payments,
};
use common::*;

struct Till {
    w: World,
    owner: Actor,
    branch: String,
    cash: String,
    bank: String,
    mobile: String,
    store: String,
    piece: String,
    today: String,
    fuel: String,
}

/// A shop with 100,000 in cash and 100 sodas at 1,000 each.
fn till() -> Till {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let (_, piece, _) = w.product("SODA");
    let store = w.location(&branch, "Store");
    let today = context::my_permissions(&w.db, &owner).unwrap().today;
    pricing::set_price(
        &mut w.db,
        &owner,
        "price-000001",
        &PriceInput {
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
    w.fund(&branch, "100000");
    let fuel = money::save_expense_category(&mut w.db, &owner, None, "Fuel", true).unwrap()[0]
        .id
        .clone();
    Till {
        cash: w.account(&branch, "cash"),
        bank: w.account(&branch, "bank"),
        mobile: w.account(&branch, "mobile_money"),
        w,
        owner,
        branch,
        store,
        piece,
        today,
        fuel,
    }
}

#[test]
fn a_new_business_can_choose_what_an_expense_was_for() {
    let mut w = world();
    let owner = w.owner.clone();
    let seller = w.staff("Neema", "Cashier", None);
    assert!(
        money::list_expense_categories(&w.db, &seller)
            .unwrap()
            .is_empty()
    );
    // Only the owner's sign-in makes the list, and only once.
    assert!(!money::start_expense_categories(&mut w.db, &seller).unwrap());
    assert!(money::start_expense_categories(&mut w.db, &owner).unwrap());
    assert!(!money::start_expense_categories(&mut w.db, &owner).unwrap());
    let kinds = money::list_expense_categories(&w.db, &seller).unwrap();
    assert!(kinds.len() == 12 && kinds.iter().all(|kind| kind.is_active));
    assert_eq!(w.audit_count("expense.categories_started"), 1);

    // What the owner stops using does not come back.
    let rent = kinds.iter().find(|kind| kind.name == "Rent").unwrap();
    let stopped = Some((&rent.id[..], rent.version));
    money::save_expense_category(&mut w.db, &owner, stopped, "Rent", false).unwrap();
    assert!(!money::start_expense_categories(&mut w.db, &owner).unwrap());
    let kinds = money::list_expense_categories(&w.db, &owner).unwrap();
    assert!(
        !kinds
            .iter()
            .find(|kind| kind.name == "Rent")
            .unwrap()
            .is_active
    );
}

#[test]
fn a_business_with_its_own_kinds_of_expense_keeps_only_those() {
    let mut till = till();
    let owner = till.owner.clone();
    assert!(!money::start_expense_categories(&mut till.w.db, &owner).unwrap());
    let kinds = money::list_expense_categories(&till.w.db, &owner).unwrap();
    assert_eq!(
        kinds.iter().map(|kind| &kind.name[..]).collect::<Vec<_>>(),
        ["Fuel"]
    );
}

#[test]
fn a_branch_waits_for_the_kinds_of_expense_of_the_first_computer() {
    let mut w = world();
    let owner = w.owner.clone();
    w.db.transaction(|tx| {
        let device = tx.query_row("SELECT id FROM device", [], |row| row.get::<_, String>(0))?;
        audit::append(
            tx,
            &audit::Entry {
                id: "joined",
                business_id: &owner.business_id,
                branch_id: None,
                device_id: &device,
                actor_user_id: &owner.user_id,
                action: "sync.joined",
                entity_type: "device",
                entity_id: Some(&device),
                occurred_at: "2026-01-01T00:00:00Z",
                reason: None,
                before_json: None,
                after_json: None,
            },
        )
    })
    .unwrap();
    assert!(!money::start_expense_categories(&mut w.db, &owner).unwrap());
}

#[test]
fn a_connected_computer_shows_only_the_money_that_it_keeps() {
    let mut t = till();
    let owner = t.owner.clone();
    let today = t.today.clone();
    // Made while every branch was on this computer, so it has accounts here.
    locations::create_branch(&mut t.w.db, &owner, "ARUSHA", "Arusha").unwrap();
    assert_eq!(money::list_accounts(&t.w.db, &owner).unwrap().len(), 6);
    t.w.db
        .transaction(|tx| {
            tx.execute(
                "INSERT INTO sync_connection(id,business_id,device_id,epoch,server_url,server_key,enrolled_at)
                 SELECT 1,business_id,id,1,'https://example.test',zeroblob(32),'2026-01-01T00:00:00Z' FROM device",
                [],
            )
        })
        .unwrap();
    // From now on the other branch keeps its own money, and its balance would
    // never move here.
    let here = money::list_accounts(&t.w.db, &owner).unwrap();
    assert!(here.len() == 3 && here.iter().all(|a| a.branch_id == t.branch));
    let position = money::cash_position(&t.w.db, &owner, &today, &today).unwrap();
    assert_eq!(position.accounts.len(), 3);
}

fn tender(method: Method, account: Option<&str>) -> Tender {
    Tender {
        method,
        reference: None,
        account_id: account.map(str::to_owned),
        allow_repeated_reference: false,
    }
}

impl Till {
    fn held(&self, account: &str) -> String {
        money::list_accounts(&self.w.db, &self.owner)
            .unwrap()
            .into_iter()
            .find(|a| a.id == account)
            .unwrap()
            .balance
            .unwrap()
    }

    fn record(&self, doc_type: RecordType, account: &str, amount: &str) -> RecordInput {
        RecordInput {
            doc_type,
            account_id: account.into(),
            to_account_id: None,
            category_id: (doc_type == RecordType::Expense).then(|| self.fuel.clone()),
            amount: amount.into(),
            payee: None,
            reference: None,
            note: None,
            post_now: false,
        }
    }

    fn save_as(
        &mut self,
        actor: &Actor,
        request: &str,
        input: &RecordInput,
    ) -> Result<MoneyRecord, OpsError> {
        money::create_record(&mut self.w.db, actor, request, input)
    }

    fn save(&mut self, request: &str, input: &RecordInput) -> Result<MoneyRecord, OpsError> {
        let owner = self.owner.clone();
        self.save_as(&owner, request, input)
    }

    fn sell(
        &mut self,
        request: &str,
        quantity: &str,
        total: &str,
        by: Tender,
    ) -> Result<Sale, OpsError> {
        sales::post_sale(
            &mut self.w.db,
            &self.owner,
            request,
            &PostSaleInput {
                draft: None,
                sale: Some(SaleInput {
                    location_id: self.store.clone(),
                    customer_id: None,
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
                payment: Some(SalePayment {
                    amount: total.into(),
                    tender: by,
                }),
            },
        )
    }

    fn count(&self, account: &str, counted: &str) -> CountInput {
        CountInput {
            account_id: account.into(),
            counted: counted.into(),
            reason: None,
            close_shift: false,
            accept_now: false,
        }
    }
}

#[test]
fn every_payment_reaches_the_right_account() {
    let mut t = till();
    t.sell("sale-000001", "5", "5000", tender(Method::Cash, None))
        .unwrap();
    let sale = t
        .sell(
            "sale-000002",
            "10",
            "10000",
            tender(Method::MobileMoney, None),
        )
        .unwrap();
    assert_eq!(
        (t.held(&t.cash), t.held(&t.mobile)),
        ("105,000".into(), "10,000".into())
    );

    // A second bank account is used only when it is named.
    let second = money::save_account(
        &mut t.w.db,
        &t.owner,
        None,
        &AccountInput {
            name: "NMB".into(),
            branch_id: t.branch.clone(),
            kind: "bank".into(),
            is_default: false,
        },
    )
    .unwrap();
    t.sell(
        "sale-000003",
        "2",
        "2000",
        tender(Method::Bank, Some(&second.id)),
    )
    .unwrap();
    assert_eq!(
        (t.held(&second.id), t.held(&t.bank)),
        ("2,000".into(), "0".into())
    );
    // The wrong kind of account refuses the whole sale.
    let bank = t.bank.clone();
    refused!(
        t.sell(
            "sale-000004",
            "1",
            "1000",
            tender(Method::Cash, Some(&bank))
        ),
        OpsError::Invalid {
            field: "accountId",
            ..
        }
    );
    assert_eq!(
        t.w.count("SELECT count(*) FROM sale WHERE status='posted'"),
        3
    );

    returns::post_return(
        &mut t.w.db,
        &t.owner,
        "return-00001",
        &ReturnInput {
            sale_id: sale.summary.id.clone(),
            reason: "Flat".into(),
            lines: vec![ReturnLineInput {
                sale_line_id: sale.lines[0].id.clone(),
                quantity: "3".into(),
                in_base_units: false,
                disposition: Disposition::Damaged,
                note: None,
            }],
            refund: Some(tender(Method::Cash, None)),
        },
    )
    .unwrap();
    assert_eq!(t.held(&t.cash), "102,000");
    let entries = money::list_entries(&t.w.db, &t.owner, &MoneyFilter::default()).unwrap();
    assert_eq!(
        (
            entries.items[0].entry_type.as_str(),
            entries.items[0].amount.as_str(),
            entries.items[0].source_number.as_str()
        ),
        ("customer_refund", "-3,000", "MAIN-RFD-000001")
    );
    assert!(
        entries
            .items
            .iter()
            .all(|e| !e.actor_name.is_empty() && !e.source_number.is_empty())
    );

    let position = money::cash_position(&t.w.db, &t.owner, &t.today, &t.today).unwrap();
    assert_eq!(
        (position.opening.as_str(), position.closing.as_str()),
        ("0", "114,000")
    );
    t.w.assert_ledger_sound();
}

#[test]
fn a_reversed_payment_leaves_the_account_again() {
    let mut t = till();
    let customer = customers::create_customer(
        &mut t.w.db,
        &t.owner,
        &customers::CustomerInput {
            name: "Juma".into(),
            phone: None,
            note: None,
        },
    )
    .unwrap();
    customers::configure_credit(&mut t.w.db, &t.owner, &customer.id, 1, true, None).unwrap();
    let sale = PostSaleInput {
        draft: None,
        sale: Some(SaleInput {
            location_id: t.store.clone(),
            customer_id: Some(customer.id.clone()),
            note: None,
            lines: vec![SaleLineInput {
                product_unit_id: t.piece.clone(),
                quantity: "4".into(),
                unit_price: None,
                discount: None,
            }],
        }),
        expected_total: "4000".into(),
        use_credit: None,
        payment: Some(SalePayment {
            amount: "4000".into(),
            tender: tender(Method::Cash, None),
        }),
    };
    let sale = sales::post_sale(&mut t.w.db, &t.owner, "sale-000001", &sale).unwrap();
    assert_eq!(t.held(&t.cash), "104,000");
    payments::reverse_payment(&mut t.w.db, &t.owner, &sale.payments[0].id, "Fake note").unwrap();
    assert_eq!(t.held(&t.cash), "100,000");
    // The database refuses to hold a payment entry twice or to rewrite history.
    for attack in [
        "UPDATE cash_entry SET amount_minor=1",
        "DELETE FROM cash_entry",
        "INSERT INTO cash_entry SELECT 'copy',business_id,branch_id,account_id,device_id,shift_id,entry_type,amount_minor,
           source_type,source_id,reverses_id,actor_user_id,occurred_at,business_date FROM cash_entry WHERE source_type='payment' LIMIT 1",
        "INSERT INTO cash_entry SELECT 'theft',business_id,branch_id,account_id,device_id,shift_id,'expense',-99999999999,
           'cash_document','nothing',NULL,actor_user_id,occurred_at,business_date FROM cash_entry LIMIT 1",
    ] {
        assert!(t.w.db.transaction(|tx| tx.execute(attack, [])).is_err(), "{attack}");
    }
    t.w.assert_ledger_sound();
}

#[test]
fn expenses_wait_for_someone_else_and_never_spend_missing_cash() {
    let mut t = till();
    let mary = t.w.staff("mary", "Store Manager", None);
    let peter = t.w.staff("peter", "Cashier", Some(&t.branch.clone()));
    let input = t.record(RecordType::Expense, &t.cash, "30000");
    let asked = t.save_as(&peter, "expense-0001", &input).unwrap();
    assert_eq!(
        t.save_as(&peter, "expense-0001", &input).unwrap().id,
        asked.id
    );
    assert_eq!(
        (asked.status.as_str(), t.held(&t.cash)),
        ("pending", "100,000".into())
    );
    refused!(
        money::decide_expense(&mut t.w.db, &mary, &asked.id, true, None),
        OpsError::Denied { .. }
    );
    refused!(
        t.save_as(
            &mary,
            "expense-0002",
            &RecordInput {
                post_now: true,
                ..input.clone()
            }
        ),
        OpsError::Denied { .. }
    );
    assert_eq!(
        insight::alerts(&t.w.db, &t.owner)
            .unwrap()
            .iter()
            .find(|a| a.kind == "expense_approvals")
            .map(|a| a.count),
        Some(1)
    );
    let done = money::decide_expense(&mut t.w.db, &t.owner, &asked.id, true, None).unwrap();
    assert_eq!(
        (done.status.as_str(), t.held(&t.cash)),
        ("posted", "70,000".into())
    );
    refused!(
        money::decide_expense(&mut t.w.db, &t.owner, &asked.id, true, None),
        OpsError::Conflict(_)
    );

    // 70,000 is there, so 80,000 cannot be approved, and nothing half-happens.
    let big = t.record(RecordType::Expense, &t.cash, "80000");
    let big = t.save_as(&mary, "expense-0003", &big).unwrap();
    refused!(
        money::decide_expense(&mut t.w.db, &t.owner, &big.id, true, None),
        OpsError::Conflict(_)
    );
    let position = money::cash_position(&t.w.db, &t.owner, &t.today, &t.today).unwrap();
    assert_eq!(position.pending_expenses, "80,000");
    let refused =
        money::decide_expense(&mut t.w.db, &mary, &big.id, false, Some("Too much")).unwrap();
    assert_eq!(refused.status, "rejected");

    let undone = money::reverse_record(&mut t.w.db, &t.owner, &asked.id, "Returned").unwrap();
    assert_eq!(
        (undone.status.as_str(), t.held(&t.cash)),
        ("reversed", "100,000".into())
    );
    refused!(
        money::reverse_record(&mut t.w.db, &t.owner, &asked.id, "Again"),
        OpsError::Conflict(_)
    );
    t.w.assert_ledger_sound();
}

#[test]
fn transfers_move_money_without_creating_any() {
    let mut t = till();
    let to_bank = RecordInput {
        to_account_id: Some(t.bank.clone()),
        ..t.record(RecordType::Transfer, &t.cash, "60000")
    };
    let moved = t.save("transfer-001", &to_bank).unwrap();
    t.save("transfer-001", &to_bank).unwrap();
    assert_eq!(
        (t.held(&t.cash), t.held(&t.bank)),
        ("40,000".into(), "60,000".into())
    );
    refused!(t.save("transfer-002", &to_bank), OpsError::Conflict(_));
    let position = money::cash_position(&t.w.db, &t.owner, &t.today, &t.today).unwrap();
    assert_eq!(position.closing, "100,000");
    let drawn = t.record(RecordType::Drawing, &t.bank, "10000");
    t.save("drawing-0001", &drawn).unwrap();
    let put_in = t.record(RecordType::Contribution, &t.mobile, "5000");
    t.save("contrib-0001", &put_in).unwrap();
    let again = t.record(RecordType::Opening, &t.cash, "1");
    refused!(t.save("opening-0002", &again), OpsError::Conflict(_));
    // Another branch's account is written by its own computer.
    let two = locations::create_branch(&mut t.w.db, &t.owner, "TWO", "Second")
        .unwrap()
        .id;
    let away = RecordInput {
        to_account_id: Some(t.w.account(&two, "cash")),
        ..t.record(RecordType::Transfer, &t.cash, "1")
    };
    refused!(
        t.save("transfer-003", &away),
        OpsError::Invalid {
            field: "toAccountId",
            ..
        }
    );
    money::reverse_record(&mut t.w.db, &t.owner, &moved.id, "Never banked").unwrap();
    assert_eq!(
        (t.held(&t.cash), t.held(&t.bank)),
        ("100,000".into(), "-10,000".into())
    );
    t.w.assert_ledger_sound();
}

#[test]
fn closing_a_shift_shows_the_difference_and_who_accepts_it() {
    let mut t = till();
    let peter = t.w.staff("peter", "Cashier", Some(&t.branch.clone()));
    refused!(
        money::open_shift(&mut t.w.db, &peter, "shift-000001", &t.cash, "99000"),
        OpsError::Conflict(_)
    );
    let shift = money::open_shift(&mut t.w.db, &peter, "shift-000002", &t.cash, "100000").unwrap();
    refused!(
        money::open_shift(&mut t.w.db, &t.owner, "shift-000003", &t.cash, "100000"),
        OpsError::Conflict(_)
    );
    t.sell("sale-000001", "5", "5000", tender(Method::Cash, None))
        .unwrap();
    assert_eq!(
        t.w.count("SELECT count(*) FROM cash_entry WHERE shift_id IS NOT NULL"),
        1
    );
    let mut close = CountInput {
        close_shift: true,
        ..t.count(&t.cash, "104500")
    };
    refused!(
        money::submit_count(&mut t.w.db, &peter, "count-000001", &close),
        OpsError::Invalid {
            field: "reason",
            ..
        }
    );
    close.reason = Some("Wrong change".into());
    let counted = money::submit_count(&mut t.w.db, &peter, "count-000002", &close).unwrap();
    assert_eq!(
        (
            counted.expected.as_str(),
            counted.difference.as_str(),
            counted.status.as_str()
        ),
        ("105,000", "-500", "pending")
    );
    assert_eq!(counted.shift_id.as_deref(), Some(shift.id.as_str()));
    assert_eq!(t.held(&t.cash), "105,000");
    // The same shortage cannot be claimed twice, and nobody accepts their own.
    let again = CountInput {
        reason: Some("x".into()),
        ..t.count(&t.cash, "104500")
    };
    refused!(
        money::submit_count(&mut t.w.db, &t.owner, "count-000003", &again),
        OpsError::Conflict(_)
    );
    refused!(
        money::decide_count(&mut t.w.db, &peter, &counted.id, true, None),
        OpsError::Denied { .. }
    );
    money::decide_count(&mut t.w.db, &t.owner, &counted.id, true, None).unwrap();
    assert_eq!(t.held(&t.cash), "104,500");
    assert!(
        t.w.db
            .transaction(|tx| tx.execute("UPDATE cash_count SET counted_minor=1", []))
            .is_err()
    );

    // A rejected difference changes nothing; an exact count needs nobody.
    let off = CountInput {
        reason: Some("Guess".into()),
        ..t.count(&t.cash, "1")
    };
    let off = money::submit_count(&mut t.w.db, &t.owner, "count-000004", &off).unwrap();
    money::decide_count(&mut t.w.db, &t.owner, &off.id, false, Some("Count again")).unwrap();
    let exact = t.count(&t.cash, "104500");
    let exact = money::submit_count(&mut t.w.db, &t.owner, "count-000005", &exact).unwrap();
    assert_eq!(
        (exact.status.as_str(), exact.difference.as_str()),
        ("posted", "0")
    );
    // An overdrawn bank statement is accepted at once by the owner.
    let bank = CountInput {
        reason: Some("Bank charge".into()),
        accept_now: true,
        ..t.count(&t.mobile, "250")
    };
    money::submit_count(&mut t.w.db, &t.owner, "count-000006", &bank).unwrap();
    assert_eq!(t.held(&t.mobile), "250");
    t.w.assert_ledger_sound();
}

#[test]
fn accounts_are_kept_apart_by_branch_and_role() {
    let mut t = till();
    let two = locations::create_branch(&mut t.w.db, &t.owner, "TWO", "Second")
        .unwrap()
        .id;
    let away = t.w.staff("asha", "Store Manager", Some(&two));
    let seller = t.w.staff("sam", "Seller", Some(&two));
    let seen = money::list_accounts(&t.w.db, &away).unwrap();
    assert!(
        seen.len() == 3
            && seen
                .iter()
                .all(|a| a.branch_id == two && a.balance.is_some())
    );
    let seen = money::list_accounts(&t.w.db, &seller).unwrap();
    assert!(seen.iter().all(|a| a.balance.is_none()));
    refused!(
        money::cash_position(&t.w.db, &seller, &t.today, &t.today),
        OpsError::Denied { .. }
    );
    let position = money::cash_position(&t.w.db, &away, &t.today, &t.today).unwrap();
    assert_eq!(position.closing, "0");
    assert!(
        money::list_entries(&t.w.db, &away, &MoneyFilter::default())
            .unwrap()
            .items
            .is_empty()
    );
    let input = t.record(RecordType::Expense, &t.cash, "1");
    refused!(
        t.save_as(&away, "expense-0001", &input),
        OpsError::Denied { .. }
    );

    let bank = money::list_accounts(&t.w.db, &t.owner)
        .unwrap()
        .into_iter()
        .find(|a| a.id == t.bank)
        .unwrap();
    refused!(
        money::set_account_active(&mut t.w.db, &t.owner, &bank.id, bank.version, false),
        OpsError::Conflict(_)
    );
    let crdb = money::save_account(
        &mut t.w.db,
        &t.owner,
        None,
        &AccountInput {
            name: "CRDB".into(),
            branch_id: t.branch.clone(),
            kind: "bank".into(),
            is_default: true,
        },
    )
    .unwrap();
    assert!(crdb.is_default);
    let bank = money::set_account_active(&mut t.w.db, &t.owner, &bank.id, bank.version + 1, false)
        .unwrap();
    assert!(!bank.is_active);
    t.w.assert_ledger_sound();
}

/// Ten people spend from one till at the same moment.
#[test]
fn concurrent_spending_cannot_empty_the_till_twice() {
    let mut t = till();
    let file = path(&t.w.dir);
    let input = RecordInput {
        post_now: true,
        ..t.record(RecordType::Expense, &t.cash, "30000")
    };
    let barrier = Arc::new(Barrier::new(10));
    let threads: Vec<_> = (0..10)
        .map(|n| {
            let (file, input, owner, barrier) = (
                file.clone(),
                input.clone(),
                t.owner.clone(),
                barrier.clone(),
            );
            std::thread::spawn(move || {
                let mut db = Database::open(file, &KEY).unwrap();
                barrier.wait();
                money::create_record(&mut db, &owner, &format!("spend-{n:06}"), &input).is_ok()
            })
        })
        .collect();
    let spent: usize = threads
        .into_iter()
        .map(|t| usize::from(t.join().unwrap()))
        .sum();
    assert_eq!((spent, t.held(&t.cash)), (3, "10,000".into()));
    t.w.assert_ledger_sound();
}
