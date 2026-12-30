//! A trading business with a priced product, a supplier and a customer.
//! The including test declares `mod common;` first.
#![allow(dead_code)]

use bm_core::actor::Actor;
use business_manager_operations::context;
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

use super::common::*;

pub struct Firm {
    pub w: World,
    pub owner: Actor,
    pub branch: String,
    pub store: String,
    pub product: String,
    pub piece: String,
    pub supplier: String,
    pub customer: String,
    pub today: String,
}

pub fn cash() -> Tender {
    Tender {
        method: Method::Cash,
        reference: None,
        account_id: None,
        allow_repeated_reference: false,
    }
}

pub fn firm() -> Firm {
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
    pub fn deliver(&mut self, request: &str, quantity: &str, cost: Option<&str>) -> Receipt {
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

    pub fn sell(&mut self, request: &str, quantity: &str, total: &str, paid: Option<&str>) -> Sale {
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

    pub fn give_back(&mut self, request: &str, sale: &Sale, quantity: &str) {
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

    pub fn adjust(&mut self, request: &str, quantity: &str, direction: &str) {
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

    pub fn expense(&mut self, request: &str, amount: &str) {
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

    pub fn request(&self, kind: ReportKind) -> ReportRequest {
        ReportRequest {
            kind,
            date_from: Some(self.today.clone()),
            date_to: Some(self.today.clone()),
            branch_id: None,
        }
    }

    pub fn run(&self, kind: ReportKind) -> Report {
        reports::run_report(&self.w.db, &self.owner, &self.request(kind)).unwrap()
    }

    /// Buys, pays, sends back, sells, takes back, spends and counts the till.
    pub fn trade(&mut self) {
        let receipt = self.deliver("receipt-0001", "20", Some("100"));
        let invoice = |amount: &str, quantity: &str| InvoiceInput {
            supplier_id: self.supplier.clone(),
            branch_id: self.branch.clone(),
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
        payables::record_invoice(&mut self.w.db, &self.owner, "invoice-0001", &bill).unwrap();
        payables::pay_supplier(
            &mut self.w.db,
            &self.owner,
            "payment-0001",
            &SupplierPaymentInput {
                supplier_id: self.supplier.clone(),
                branch_id: self.branch.clone(),
                amount: "1000".into(),
                tender: cash(),
                note: None,
                allocations: None,
            },
        )
        .unwrap();
        payables::return_to_supplier(
            &mut self.w.db,
            &self.owner,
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
        let sale = self.sell("sale-000001", "6", "1800", Some("500"));
        self.give_back("return-00001", &sale, "1");
        self.expense("expense-0001", "40");
        let account = self.w.account(&self.branch, "cash");
        money::submit_count(
            &mut self.w.db,
            &self.owner,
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
    }

    /// Every report, without the time it was made.
    pub fn all_reports(&self) -> Vec<Report> {
        ALL_REPORTS
            .iter()
            .map(|kind| Report {
                generated_at: String::new(),
                ..self.run(*kind)
            })
            .collect()
    }
}
