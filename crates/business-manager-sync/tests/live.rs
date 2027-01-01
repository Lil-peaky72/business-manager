//! Two computers with real encrypted databases against the real service.
//!
//! Needs Node and PostgreSQL, so these run only when asked for:
//! `BM_TEST_DATABASE_URL=postgres://… cargo test -- --ignored`

#[path = "../../business-manager-operations/tests/common/mod.rs"]
mod common;
#[path = "../../business-manager-operations/tests/common/firm.rs"]
mod firm;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::staff::{self, ManagerInput};
use business_manager_identity::{Identity, Registration};
use business_manager_operations::catalog::{self, ProductInput, UnitInput};
use business_manager_operations::customers::{self, CustomerInput};
use business_manager_operations::locations::{self, LocationInput};
use business_manager_operations::notices::{self, NoticeInput};
use business_manager_operations::payments::{Method, Tender};
use business_manager_operations::pricing::{self, PriceInput};
use business_manager_operations::sales::{
    self, PostSaleInput, Sale, SaleInput, SaleLineInput, SalePayment,
};
use business_manager_operations::stock::{self, DocumentInput, DocumentType, LineInput};
use business_manager_operations::{OpsError, context, integrity, money};
use business_manager_recovery as recovery;
use business_manager_sync::*;

/// The operating system's part is tested where there is one.
struct Unprotected;

impl recovery::KeyProtector for Unprotected {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    fn unprotect(&self, protected: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
        Ok(protected.to_vec().into())
    }
}

const DB_KEY: [u8; 32] = [0x33; 32];
const PASSWORD: &str = "correct horse battery";

struct Service {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    url: String,
}

impl Service {
    fn start() -> Self {
        Self::with(&[])
    }
    fn with(options: &[&str]) -> Self {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../server");
        let mut child = Command::new("node")
            .arg("test/live.ts")
            .args(options)
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node is needed for this test");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut service = Self {
            child,
            input,
            output,
            url: String::new(),
        };
        service.url = service.line();
        assert!(service.url.starts_with("http"), "the service did not start");
        service
    }
    fn line(&mut self) -> String {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        line.trim().to_owned()
    }
    fn code(&mut self, request: &str) -> String {
        writeln!(self.input, "{request}").unwrap();
        self.line()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "stop");
        let _ = self.child.wait();
    }
}

/// Fails on purpose: `1` loses the request, `2` loses the answer.
#[derive(Default)]
struct Faults(AtomicU32);

struct Flaky(HttpTransport, Arc<Faults>);

impl Transport for Flaky {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        match self.1.0.swap(0, Ordering::SeqCst) {
            1 => Err("no route to host".into()),
            2 => {
                self.0.send(request)?;
                Err("connection reset".into())
            }
            _ => self.0.send(request),
        }
    }
}

struct Pc {
    dir: tempfile::TempDir,
    store: Mutex<Database>,
    client: Client,
    faults: Arc<Faults>,
    owner: Actor,
    branch: String,
    location: String,
}

fn client(url: &str, key: u8, faults: &Arc<Faults>) -> Client {
    Client::new(
        Box::new(Flaky(HttpTransport::new(url).unwrap(), faults.clone())),
        &[key; 32],
    )
}

fn open(dir: &tempfile::TempDir) -> Database {
    Database::open(dir.path().join("business.db"), &DB_KEY).unwrap()
}

fn sign_in(dir: &tempfile::TempDir) -> Actor {
    enter(dir, "owner").unwrap()
}

/// Signs in with the password everyone uses here; `None` when that is refused.
fn enter(dir: &tempfile::TempDir, login: &str) -> Option<Actor> {
    let identity = Identity::new(Mutex::new(open(dir))).unwrap();
    identity.login(login, PASSWORD.to_owned().into()).ok()?;
    Some(identity.require_actor().unwrap())
}

fn new_branch(prefix: &str, name: &str, manager: &str, login: &str) -> BranchInput {
    BranchInput {
        branch_id: None,
        name: name.into(),
        number_prefix: prefix.into(),
        manager: ManagerInput {
            employee_id: None,
            full_name: manager.into(),
            phone: None,
            login: login.into(),
        },
    }
}

impl Pc {
    fn db<T>(&self, work: impl FnOnce(&mut Database) -> T) -> T {
        work(&mut self.store.lock().unwrap())
    }
    fn sync(&self) -> Result<Outcome, SyncError> {
        sync_once(&self.store, &self.client)
    }
    fn count(&self, sql: &str) -> i64 {
        self.db(|db| db.read(|c| c.query_row(sql, [], |r| r.get(0))).unwrap())
    }
    fn state(&self) -> &'static str {
        self.db(|db| status(db, &self.owner).unwrap().state)
    }
    fn assert_sound(&self) {
        let failed: Vec<_> = self
            .db(|db| {
                assert!(db.integrity_check().unwrap().is_clean());
                db.read(|c| integrity::record_checks(c, &self.owner.business_id))
            })
            .unwrap()
            .into_iter()
            .filter(|c| !c.ok)
            .collect();
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// The first computer: a registered business with a year behind it.
    fn first(url: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Identity::new(Mutex::new(open(&dir)))
            .unwrap()
            .register(Registration {
                business_name: "Test Traders".into(),
                owner_name: "Test Owner".into(),
                login: "owner".into(),
                password: PASSWORD.to_owned().into(),
            })
            .unwrap();
        let owner = sign_in(&dir);
        let mut db = open(&dir);
        let branch = locations::list_branches(&db, &owner).unwrap()[0].id.clone();
        let location = add_location(&mut db, &owner, &branch, "Store");
        let faults = Arc::new(Faults::default());
        Self {
            client: client(url, 1, &faults),
            dir,
            store: Mutex::new(db),
            faults,
            owner,
            branch,
            location,
        }
    }

    fn product(&self, sku: &str) -> String {
        self.db(|db| {
            let units = catalog::list_units(db, &self.owner).unwrap();
            let unit = match units.iter().find(|u| u.name == "Piece") {
                Some(unit) => unit.id.clone(),
                None => {
                    catalog::create_unit(
                        db,
                        &self.owner,
                        &UnitInput {
                            name: "Piece".into(),
                            symbol: "pc".into(),
                        },
                    )
                    .unwrap()
                    .id
                }
            };
            let made = catalog::create_product(
                db,
                &self.owner,
                &ProductInput {
                    sku: sku.into(),
                    name: format!("Product {sku}"),
                    description: None,
                    category_id: None,
                    base_unit_id: unit,
                    qty_scale: 0,
                    reorder_level: None,
                    barcode: None,
                },
            )
            .unwrap();
            let piece = made.units[0].id.clone();
            let today = context::my_permissions(db, &self.owner).unwrap().today;
            pricing::set_price(
                db,
                &self.owner,
                &format!("price-{piece}")[..32],
                &PriceInput {
                    product_unit_id: piece.clone(),
                    min_quantity: None,
                    unit_price: "1000".into(),
                    valid_from: today,
                    valid_to: None,
                },
            )
            .unwrap();
            piece
        })
    }

    fn stock_up(&self, request: &str, piece: &str, quantity: &str) {
        self.db(|db| {
            stock::create_document(
                db,
                &self.owner,
                request,
                &DocumentInput {
                    doc_type: DocumentType::Receipt,
                    location_id: self.location.clone(),
                    supplier_name: None,
                    reference: None,
                    reason: None,
                    lines: vec![LineInput {
                        product_unit_id: piece.into(),
                        quantity: quantity.into(),
                        unit_cost: None,
                        direction: None,
                    }],
                    post_now: false,
                    counted_as_of: None,
                },
            )
            .unwrap();
        });
    }

    fn sell(&self, request: &str, piece: &str, quantity: u32) -> Result<Sale, OpsError> {
        let total = (quantity * 1000).to_string();
        self.db(|db| {
            sales::post_sale(
                db,
                &self.owner,
                request,
                &PostSaleInput {
                    draft: None,
                    sale: Some(SaleInput {
                        location_id: self.location.clone(),
                        customer_id: None,
                        note: None,
                        lines: vec![SaleLineInput {
                            product_unit_id: piece.into(),
                            quantity: quantity.to_string(),
                            unit_price: None,
                            discount: None,
                        }],
                    }),
                    expected_total: total.clone(),
                    use_credit: None,
                    payment: Some(SalePayment {
                        amount: total,
                        tender: Tender {
                            method: Method::Cash,
                            reference: None,
                            account_id: None,
                            allow_repeated_reference: false,
                        },
                    }),
                },
            )
        })
    }

    fn customer(&self, name: &str) -> customers::Customer {
        self.db(|db| {
            customers::list_customers(db, &self.owner, &Default::default())
                .unwrap()
                .items
                .into_iter()
                .find(|c| c.name.starts_with(name))
                .unwrap_or_else(|| panic!("no customer {name}"))
        })
    }

    fn rename(&self, from: &str, to: &str) {
        let c = self.customer(from);
        self.db(|db| {
            customers::update_customer(
                db,
                &self.owner,
                &c.id,
                c.version,
                &CustomerInput {
                    name: to.into(),
                    phone: None,
                    note: None,
                },
            )
            .unwrap()
        });
    }

    /// Opens a branch, and lets the owner in on its computer too.
    fn second(&self, url: &str) -> Pc {
        let b = self.branch_with_manager(url);
        let invitation = invite_person(&self.store, &self.owner, None, &b.branch).unwrap();
        self.sync().unwrap();
        let login = accept(&b.store, &b.client, &invitation.code, PASSWORD).unwrap();
        assert_eq!(login, "owner");
        Pc {
            owner: sign_in(&b.dir),
            ..b
        }
    }

    /// Opens a branch whose manager, Amina, sets up its computer from nothing.
    fn branch_with_manager(&self, url: &str) -> Pc {
        let input = new_branch("two", "Second", "Amina Juma", "amina");
        let invitation = open_branch(&self.store, &self.owner, &input).unwrap();
        assert_eq!(
            (&invitation.person[..], &invitation.login[..]),
            ("Amina Juma", "amina")
        );
        self.sync().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let faults = Arc::new(Faults::default());
        let device = client(url, 2, &faults);
        let store = Mutex::new(open(&dir));
        let login = join(
            &store,
            &device,
            &JoinRequest {
                server_url: url,
                code: &invitation.code,
                password: PASSWORD,
            },
        )
        .unwrap();
        assert_eq!(login, "amina");
        // The code worked once and is now useless.
        let other = tempfile::tempdir().unwrap();
        let again = join(
            &Mutex::new(open(&other)),
            &client(url, 3, &faults),
            &JoinRequest {
                server_url: url,
                code: &invitation.code,
                password: PASSWORD,
            },
        );
        assert!(matches!(again, Err(SyncError::Refused { code, .. }) if code == "invalid_code"));
        // The owner has no password on this computer, and nobody can invent one.
        assert!(enter(&dir, "owner").is_none());
        let owner = enter(&dir, "amina").unwrap();
        let branch: String = store
            .lock()
            .unwrap()
            .read(|c| c.query_row("SELECT branch_id FROM device", [], |r| r.get(0)))
            .unwrap();
        let location = add_location(&mut store.lock().unwrap(), &owner, &branch, "Second store");
        Pc {
            dir,
            store,
            client: device,
            faults,
            owner,
            branch,
            location,
        }
    }
}

fn add_location(db: &mut Database, owner: &Actor, branch: &str, name: &str) -> String {
    locations::create_location(
        db,
        owner,
        &LocationInput {
            branch_id: branch.into(),
            kind: "warehouse".into(),
            name: name.into(),
            address: None,
            notes: None,
        },
    )
    .unwrap()
    .id
}

fn connected() -> (Service, Pc, String) {
    let mut service = Service::start();
    let a = Pc::first(&service.url);
    let piece = a.product("SODA");
    a.stock_up("receipt-0001", &piece, "100");
    a.sell("sale-000001", &piece, 5).unwrap();
    a.db(|db| {
        customers::create_customer(
            db,
            &a.owner,
            &CustomerInput {
                name: "Juma".into(),
                phone: None,
                note: None,
            },
        )
        .unwrap()
    });
    assert_eq!(a.state(), "local_only");
    assert_eq!(a.count("SELECT count(*) FROM outbox"), 0);
    let code = service.code("enrol");
    let url = service.url.clone();
    connect(&a.store, &a.owner, &a.client, &url, &code).unwrap();
    assert_eq!(a.state(), "pending");
    let sent = a.sync().unwrap();
    assert!(sent.sent > 5 && sent.conflicts == 0, "{sent:?}");
    assert_eq!(a.state(), "synced");
    (service, a, piece)
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn work_goes_on_offline_and_nothing_is_lost_or_doubled() {
    let (_service, a, piece) = connected();
    assert_eq!(a.count("SELECT count(*) FROM outbox WHERE instr(payload_json,'password_hash')>0 OR instr(payload_json,'argon2')>0"), 0);
    a.sell("sale-000002", &piece, 1).unwrap();
    // The request never leaves.
    a.faults.0.store(1, Ordering::SeqCst);
    assert!(matches!(a.sync(), Err(SyncError::Offline(_))));
    a.sell("sale-000003", &piece, 2).unwrap();
    assert!(
        !a.db(|db| is_due(db).unwrap()),
        "it waits before trying again"
    );
    // The service stores it, but the answer is lost on the way back.
    a.faults.0.store(2, Ordering::SeqCst);
    assert!(a.sync().is_err());
    assert_eq!(a.state(), "failed");
    assert!(a.count("SELECT count(*) FROM outbox WHERE state='pending' AND attempts>=1") >= 2);
    // The program stops in the middle of sending.
    a.db(|db| {
        db.transaction(|tx| {
            tx.execute(
                "UPDATE outbox SET state='sending' WHERE state='pending'",
                [],
            )
        })
        .unwrap()
    });
    a.sync().unwrap();
    assert_eq!(a.state(), "synced");
    assert_eq!(
        a.count("SELECT count(*) FROM outbox WHERE state<>'synced'"),
        0
    );
    assert_eq!(a.sync().unwrap(), Outcome::default());
    assert!(
        a.db(|db| db.transaction(|tx| tx.execute("DELETE FROM outbox", [])))
            .is_err()
    );
    a.assert_sound();
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn a_second_branch_shares_the_catalogue_and_keeps_its_own_stock_and_cash() {
    let (service, a, piece) = connected();
    let b = a.second(&service.url);
    b.assert_sound();
    // Everything needed to trade arrived, and none of the other branch's trade.
    assert_eq!(b.count("SELECT count(*) FROM price"), 1);
    assert_eq!(
        b.count("SELECT count(*) FROM sale") + b.count("SELECT count(*) FROM stock_movement"),
        0
    );
    refused_stock(&b, &piece);
    b.stock_up("receipt-0001", &piece, "10");
    let sale = b.sell("sale-000001", &piece, 3).unwrap();
    assert_eq!(sale.summary.number.as_deref(), Some("TWO-SAL-000001"));
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(a.count("SELECT count(*) FROM sale"), 1);
    let joined = |pc: &Pc| pc.db(|db| status(db, &pc.owner).unwrap().joined);
    assert!(joined(&b) && !joined(&a));
    // The owner sees both branches on the first computer, and only there.
    let today = a.db(|db| context::my_permissions(db, &a.owner).unwrap().today);
    let all = all_branches(&a.store, &a.owner, &a.client, &today, &today).unwrap();
    let row = |id: &str| all.branches.iter().find(|r| r.branch_id == id).unwrap();
    let (main, two) = (row(&a.branch), row(&b.branch));
    assert!(main.is_here && !two.is_here);
    assert_eq!(
        (two.sales, two.sold.as_str()),
        (1, sale.summary.total.as_str())
    );
    assert_eq!(
        (two.net.as_str(), two.cash.as_str()),
        (two.sold.as_str(), two.sold.as_str())
    );
    assert!(two.last_sale_at.is_some() && two.last_seen_at.is_some());
    assert_eq!(all.total.sales, main.sales + 1);
    let stock = stock_everywhere(&a.store, &a.owner, &a.client, "").unwrap();
    let place = stock
        .branches
        .iter()
        .position(|x| x.id == b.branch)
        .unwrap();
    assert_eq!(stock.products[0].quantities[place], "7");
    assert!(
        stock_everywhere(&a.store, &a.owner, &a.client, "no such thing")
            .unwrap()
            .products
            .is_empty()
    );
    assert!(matches!(
        all_branches(&b.store, &b.owner, &b.client, &today, &today),
        Err(SyncError::Refused { code, .. }) if code == "first_computer_only"
    ));
    assert!(all_branches(&a.store, &a.owner, &a.client, "2026-1-1", &today).is_err());
    // Neither computer may write the other's stock or cash.
    let ours = b.db(|db| money::list_accounts(db, &b.owner).unwrap());
    assert!(ours.len() == 3 && ours.iter().all(|x| x.branch_id == b.branch));
    let wrong = b.db(|db| add_result(db, &b.owner, &a.branch));
    assert!(matches!(wrong, Err(OpsError::Conflict(_))), "{wrong:?}");
    let raw = b.db(|db| {
        db.transaction(|tx| {
            tx.execute(
                "INSERT INTO money_account(id,business_id,branch_id,name,kind,created_at,updated_at) VALUES ('x',?1,?2,'Sneaky','cash','x','x')",
                [&b.owner.business_id, &a.branch],
            )
        })
    });
    assert!(raw.is_err());
    // New products flow both ways.
    let oil = b.product("OIL");
    b.sync().unwrap();
    a.sync().unwrap();
    a.stock_up("receipt-0002", &oil, "4");
    a.sell("sale-000002", &oil, 4).unwrap();
    let known = devices(&a.store, &a.owner, &a.client).unwrap();
    assert_eq!(known.len(), 2);
    a.assert_sound();
    b.assert_sound();

    // The owner cuts the second computer off: it can read but not record.
    let device = known.iter().find(|d| d.number_prefix == "TWO").unwrap();
    revoke_device(&a.store, &a.owner, &device.device_id, "Stolen").unwrap();
    a.sync().unwrap();
    b.sell("sale-000002", &piece, 1).unwrap();
    assert!(matches!(b.sync(), Err(SyncError::Refused { code, .. }) if code == "device_revoked"));
    assert_eq!(b.state(), "revoked");
    assert!(matches!(
        b.sell("sale-000003", &piece, 1),
        Err(OpsError::Conflict(_))
    ));
    assert_eq!(b.count("SELECT count(*) FROM sale"), 2);
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn a_slow_service_takes_a_long_batch_in_parts() {
    let mut service = Service::with(&["slow"]);
    let a = Pc::first(&service.url);
    let piece = a.product("SODA");
    a.stock_up("receipt-0001", &piece, "50");
    let code = service.code("enrol");
    connect(&a.store, &a.owner, &a.client, &service.url, &code).unwrap();
    a.sync().unwrap();
    for n in 1..=8 {
        a.sell(&format!("sale-{n:06}"), &piece, 1).unwrap();
    }
    let sent = a.sync().unwrap().sent;
    assert!(sent >= 8, "{sent}");
    assert_eq!(a.state(), "synced");
    assert_eq!(
        a.count("SELECT count(*) FROM outbox WHERE state<>'synced'"),
        0
    );
    a.assert_sound();
}

fn refused_stock(b: &Pc, piece: &str) {
    assert!(matches!(
        b.sell("sale-early1", piece, 1),
        Err(OpsError::InsufficientStock(_))
    ));
}

fn add_result(db: &mut Database, owner: &Actor, branch: &str) -> Result<(), OpsError> {
    locations::create_location(
        db,
        owner,
        &LocationInput {
            branch_id: branch.into(),
            kind: "warehouse".into(),
            name: "Elsewhere".into(),
            address: None,
            notes: None,
        },
    )
    .map(|_| ())
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn clashing_edits_wait_for_a_person_and_both_computers_end_equal() {
    let (service, a, _) = connected();
    let b = a.second(&service.url);
    // Both change the same customer while apart.
    a.rename("Juma", "Juma Ally");
    b.rename("Juma", "Juma Bakari");
    a.sync().unwrap();
    let outcome = b.sync().unwrap();
    assert_eq!(outcome.conflicts, 1);
    assert_eq!(b.state(), "conflict");
    // Nothing was overwritten while the question is open.
    assert_eq!(a.customer("Juma").name, "Juma Ally");
    let waiting = b.db(|db| conflicts(db, &b.owner).unwrap());
    assert_eq!(
        (
            waiting.len(),
            waiting[0].kind.as_str(),
            waiting[0].needs_choice
        ),
        (1, "edited_elsewhere", true)
    );
    assert_eq!(waiting[0].detail["theirs"]["name"], "Juma Ally");
    b.db(|db| resolve(db, &b.owner, &waiting[0].id, "mine", "Bakari is right").unwrap());
    b.sync().unwrap();
    a.sync().unwrap();
    let (x, y) = (a.customer("Juma"), b.customer("Juma"));
    assert_eq!((&x.name, x.version), (&y.name, y.version));
    assert_eq!(x.name, "Juma Bakari");
    // The other way round.
    a.rename("Juma", "Juma C");
    b.rename("Juma", "Juma D");
    a.sync().unwrap();
    b.sync().unwrap();
    let waiting = b.db(|db| conflicts(db, &b.owner).unwrap());
    b.db(|db| resolve(db, &b.owner, &waiting[0].id, "theirs", "C is right").unwrap());
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(
        (a.customer("Juma").name, b.customer("Juma").name),
        ("Juma C".into(), "Juma C".into())
    );

    // Both add a product under one SKU. Both are real, so one is renamed.
    let _ = a.product("TEA");
    let tea = b.product("TEA");
    b.stock_up("receipt-0009", &tea, "5");
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(b.state(), "conflict");
    let sku = b.db(|db| {
        let page = catalog::list_products(db, &b.owner, &Default::default()).unwrap();
        page.items.into_iter().find(|p| p.sku == "TEA").unwrap()
    });
    b.db(|db| {
        let detail = catalog::get_product(db, &b.owner, &sku.id).unwrap();
        catalog::update_product(
            db,
            &b.owner,
            &sku.id,
            detail.product.version,
            &ProductInput {
                sku: "TEA-2".into(),
                name: "Tea of branch two".into(),
                description: None,
                category_id: None,
                base_unit_id: detail.product.base_unit_id.clone(),
                qty_scale: 0,
                reorder_level: None,
                barcode: None,
            },
        )
        .unwrap()
    });
    let taken = b.db(|db| conflicts(db, &b.owner).unwrap());
    for conflict in taken.iter().filter(|c| c.kind == "name_taken") {
        b.db(|db| resolve(db, &b.owner, &conflict.id, "mine", "Renamed").unwrap());
    }
    for _ in 0..2 {
        b.sync().unwrap();
        a.sync().unwrap();
    }
    let skus = "SELECT count(*) FROM product WHERE sku IN ('TEA','TEA-2')";
    assert_eq!((a.count(skus), b.count(skus)), (2, 2));
    assert_eq!(
        b.state(),
        "synced",
        "{:?}",
        b.db(|db| conflicts(db, &b.owner).unwrap())
    );
    a.assert_sound();
    b.assert_sound();
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn a_restored_computer_catches_up_before_it_may_record() {
    let (mut service, a, piece) = connected();
    a.sell("sale-000002", &piece, 1).unwrap(); // still queued in the backup
    let folder = tempfile::tempdir().unwrap();
    let (backup, code) = a.db(|db| {
        let data = a.dir.path();
        let new = recovery::new_code(db, &a.owner).unwrap();
        recovery::confirm_code(db, &a.owner, &new.id, &new.code).unwrap();
        let settings = recovery::BackupSettings {
            folder: folder.path().to_string_lossy().into_owned(),
            every_days: None,
            keep_last: None,
        };
        recovery::set_backup_settings(db, &a.owner, data, &settings).unwrap();
        let made = recovery::back_up(db, &a.owner, data, "0.1.0").unwrap();
        (folder.path().join(made.file_name), new.code)
    });
    a.sell("sale-000003", &piece, 2).unwrap();
    a.sync().unwrap();
    let before = a.count("SELECT sum(on_hand_base) FROM stock_balance");
    let last = a.sell("sale-000004", &piece, 4).unwrap(); // never sent: lost
    assert_eq!(last.summary.number.as_deref(), Some("MAIN-SAL-000004"));

    // Another PC, another key, the backup file and the recovery code.
    let dir = tempfile::tempdir().unwrap();
    let (prepared, restored) =
        recovery::prepare_restore(&backup, &code, dir.path(), &Unprotected).unwrap();
    assert!(restored.must_catch_up && restored.number_prefix.is_none());
    prepared.commit().unwrap();
    let key = std::fs::read(dir.path().join(recovery::KEY_FILE)).unwrap();
    let db = Database::open(dir.path().join(recovery::DATABASE_FILE), &key).unwrap();
    let faults = Arc::new(Faults::default());
    let r = Pc {
        client: client(&service.url, 9, &faults),
        store: Mutex::new(db),
        owner: a.owner.clone(),
        branch: a.branch.clone(),
        location: a.location.clone(),
        dir,
        faults,
    };
    assert!(matches!(
        r.sell("sale-000005", &piece, 1),
        Err(OpsError::Conflict(_))
    ));
    assert!(matches!(r.sync(), Err(SyncError::Refused { code, .. }) if code == "recovering"));
    assert!(finish_recovery(&r.store, &r.owner, &r.client, "Counted").is_err());
    let device: String = r.db(|db| {
        db.read(|c| c.query_row("SELECT device_id FROM sync_connection", [], |x| x.get(0)))
            .unwrap()
    });
    let code = service.code(&format!("replace {} {device}", r.owner.business_id));
    // The line drops half way; doing it again is safe.
    r.faults.0.store(2, Ordering::SeqCst);
    assert!(recover(&r.store, &r.client, &code).is_err());
    let report = recover(&r.store, &r.client, &code).unwrap();
    assert!(report.recovered > 0, "{report:?}");
    assert_eq!(
        r.count("SELECT sum(on_hand_base) FROM stock_balance"),
        before
    );
    assert_eq!(r.count("SELECT count(*) FROM sale"), 3);
    assert!(matches!(
        r.sell("sale-000005", &piece, 1),
        Err(OpsError::Conflict(_))
    ));
    finish_recovery(&r.store, &r.owner, &r.client, "Stock and cash counted").unwrap();
    let sale = r.sell("sale-000005", &piece, 1).unwrap();
    // The number printed for the lost sale is never given out again.
    assert_eq!(sale.summary.number.as_deref(), Some("MAINR2-SAL-000004"));
    r.sync().unwrap();
    assert_eq!(r.state(), "synced");
    r.assert_sound();
    // The old computer's key no longer works.
    assert!(a.sync().is_err());
}

#[test]
#[ignore = "needs Node and PostgreSQL"]
fn a_different_service_is_not_trusted() {
    let mut service = Service::start();
    let mut other = Service::start();
    let a = Pc::first(&service.url);
    let code = other.code("enrol");
    assert!(matches!(
        connect(&a.store, &a.owner, &a.client, &service.url, &code),
        Err(SyncError::Untrusted)
    ));
    assert!(matches!(
        connect(&a.store, &a.owner, &a.client, &service.url, "BM1-short"),
        Err(SyncError::Refused { .. })
    ));
    assert!(HttpTransport::new("http://example.com").is_err());
    let code = service.code("enrol");
    let url = service.url.clone();
    // A branch whose records live here cannot be left without a computer.
    let two = a.db(|db| {
        locations::create_branch(db, &a.owner, "TWO", "Second")
            .unwrap()
            .id
    });
    let other = a.db(|db| add_location(db, &a.owner, &two, "Far store"));
    let piece = a.product("SODA");
    let near = Pc {
        location: other,
        ..a
    };
    near.stock_up("receipt-0001", &piece, "1");
    let refused = connect(&near.store, &near.owner, &near.client, &url, &code);
    assert!(
        matches!(refused, Err(SyncError::Records(OpsError::Conflict(_)))),
        "{refused:?}"
    );

    let a = Pc::first(&service.url);
    connect(&a.store, &a.owner, &a.client, &url, &code).unwrap();
    assert!(connect(&a.store, &a.owner, &a.client, &url, &code).is_err());
}

/// Milestones 7 to 12 together: a day of buying, paying, selling and counting
/// is lost with the computer. Yesterday's backup and the service bring back
/// every record, and every report is the same to the last shilling.
#[test]
#[ignore = "needs Node and PostgreSQL"]
fn a_whole_trading_day_is_rebuilt_from_an_old_backup_and_the_service() {
    let mut service = Service::start();
    let mut f = firm::firm();
    let data = f.w.dir.path().to_owned();
    let drive = tempfile::tempdir().unwrap();
    let new = recovery::new_code(&mut f.w.db, &f.owner).unwrap();
    recovery::confirm_code(&mut f.w.db, &f.owner, &new.id, &new.code).unwrap();
    let settings = recovery::BackupSettings {
        folder: drive.path().to_string_lossy().into_owned(),
        every_days: None,
        keep_last: None,
    };
    recovery::set_backup_settings(&mut f.w.db, &f.owner, &data, &settings).unwrap();
    let faults = Arc::new(Faults::default());
    let talk = client(&service.url, 1, &faults);
    let code = service.code("enrol");

    // The helpers own the database; the store lends it to the sync engine.
    let lend = |f: &mut firm::Firm, work: &dyn Fn(&Mutex<Database>)| {
        let store = Mutex::new(std::mem::replace(
            &mut f.w.db,
            Database::open_in_memory(&DB_KEY).unwrap(),
        ));
        work(&store);
        f.w.db = store.into_inner().unwrap();
    };
    let owner = f.owner.clone();
    lend(&mut f, &|store| {
        connect(store, &owner, &talk, &service.url, &code).unwrap();
        sync_once(store, &talk).unwrap();
    });
    let made = recovery::back_up(&mut f.w.db, &f.owner, &data, "0.1.0").unwrap();
    f.trade();
    f.w.assert_ledger_sound();
    lend(&mut f, &|store| {
        let sent = sync_once(store, &talk).unwrap();
        assert!(sent.sent > 5 && sent.conflicts == 0, "{sent:?}");
    });
    let before = serde_json::to_value(f.all_reports()).unwrap();
    let device: String =
        f.w.db
            .read(|c| c.query_row("SELECT device_id FROM sync_connection", [], |r| r.get(0)))
            .unwrap();

    // The computer burns.
    let pc = tempfile::tempdir().unwrap();
    let file = drive.path().join(made.file_name);
    let (prepared, _) =
        recovery::prepare_restore(&file, &new.code, pc.path(), &Unprotected).unwrap();
    prepared.commit().unwrap();
    let key = std::fs::read(pc.path().join(recovery::KEY_FILE)).unwrap();
    let db = Database::open(pc.path().join(recovery::DATABASE_FILE), &key).unwrap();
    let store = Mutex::new(db);
    let talk = client(&service.url, 2, &faults);
    let code = service.code(&format!("replace {} {device}", f.owner.business_id));
    let report = recover(&store, &talk, &code).unwrap();
    assert!(report.recovered > 5, "{report:?}");
    f.w.db = store.into_inner().unwrap();
    // It can already be read, and shows what the lost computer showed.
    assert_eq!(serde_json::to_value(f.all_reports()).unwrap(), before);
    lend(&mut f, &|store| {
        finish_recovery(store, &owner, &talk, "Counted everything").unwrap();
    });
    f.w.assert_ledger_sound();
    f.sell("sale-000009", "1", "300", Some("300"));
    f.w.assert_ledger_sound();
}

/// The main shop, while a real phone joins it. `scripts/try-joining.mjs` starts
/// this one, uses the phone, and passes news on through files in one folder.
#[test]
#[ignore = "needs a phone: scripts/try-joining.mjs"]
fn the_main_shop_of_a_phone() {
    let given = |name: &str| std::env::var(name).ok();
    let (Some(folder), Some(url), Some(code)) = (
        given("BM_SHOP_FOLDER"),
        given("BM_SHOP_URL"),
        given("BM_SHOP_CODE"),
    ) else {
        return println!("not started by scripts/try-joining.mjs");
    };
    let folder = std::path::PathBuf::from(folder);
    let tell = |name: &str, text: &str| {
        let half = folder.join("half");
        std::fs::write(&half, text).unwrap();
        std::fs::rename(half, folder.join(name)).unwrap();
    };
    let a = Pc::first(&url);
    let piece = a.product("SODA");
    a.stock_up("receipt-0001", &piece, "100");
    a.sell("sale-000001", &piece, 5).unwrap();
    connect(&a.store, &a.owner, &a.client, &url, &code).unwrap();
    let input = new_branch("arusha", "Arusha", "Amina Juma", "amina");
    let invitation = open_branch(&a.store, &a.owner, &input).unwrap();
    let arusha = a
        .db(|db| locations::list_branches(db, &a.owner).unwrap())
        .into_iter()
        .find(|b| b.code == "ARUSHA")
        .unwrap()
        .id;
    let hello = NoticeInput {
        text: "Karibu, Arusha.".into(),
        branch_id: Some(arusha.clone()),
        employee_id: None,
        shown_until: None,
    };
    a.db(|db| notices::post(db, &a.owner, "notice-hello", &hello).unwrap());
    a.sync().unwrap();
    tell("invitation", &format!("{url}\n{}", invitation.code));

    let until = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while !folder.join("phone sold").exists() {
        assert!(std::time::Instant::now() < until, "the phone never sold");
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    a.sync().unwrap();
    let today = a.db(|db| context::my_permissions(db, &a.owner).unwrap().today);
    let all = all_branches(&a.store, &a.owner, &a.client, &today, &today).unwrap();
    let row = all.branches.iter().find(|r| r.branch_id == arusha).unwrap();
    assert_eq!(
        (row.sales, &row.net[..], &row.cash[..]),
        (1, "3,000", "3,000")
    );
    assert_eq!((all.total.sales, &all.total.net[..]), (2, "8,000"));
    let stock = stock_everywhere(&a.store, &a.owner, &a.client, "SODA").unwrap();
    let place = stock.branches.iter().position(|b| b.id == arusha).unwrap();
    assert_eq!(stock.products[0].quantities[place], "7");
    assert_eq!(a.count("SELECT count(*) FROM sale"), 1);
    a.product("OIL");
    a.sync().unwrap();
    a.assert_sound();
    tell(
        "all branches",
        &format!("Arusha sold {} and has 7 left", row.net),
    );
}

fn account(pc: &Pc, actor: &Actor, login: &str) -> Option<staff::Account> {
    pc.db(|db| staff::list_accounts(db, actor).unwrap())
        .into_iter()
        .find(|a| a.login == login)
}

fn role(pc: &Pc, name: &str) -> String {
    pc.db(|db| db.read(|c| c.query_row("SELECT id FROM role WHERE name=?1", [name], |r| r.get(0))))
        .unwrap()
}

/// An employee record, as the Employees page makes it.
fn hire(pc: &Pc, number: &str, name: &str, branch: Option<&str>) -> String {
    let id = format!("{:0>32}", hex::encode(number));
    pc.db(|db| {
        db.transaction(|tx| -> Result<(), OpsError> {
            tx.execute(
                "INSERT INTO employee(id,business_id,employee_number,full_name,home_branch_id,status,created_at,updated_at)
                 SELECT ?1,id,?2,?3,?4,'active','2027-01-01T00:00:00Z','2027-01-01T00:00:00Z' FROM business",
                rusqlite::params![id, number, name, branch],
            )?;
            Ok(())
        })
    })
    .unwrap();
    id
}

fn give(
    pc: &Pc,
    actor: &Actor,
    employee: &str,
    login: &str,
    password: Option<&str>,
    roles: &[(&str, Option<&str>)],
) -> Result<staff::Account, OpsError> {
    let input = staff::AccountInput {
        employee_id: employee.into(),
        login: login.into(),
        temporary_password: password.map(|p| p.to_owned().into()),
        roles: roles
            .iter()
            .map(|(id, branch)| staff::RoleChoice {
                role_id: (*id).into(),
                branch_id: branch.map(Into::into),
            })
            .collect(),
    };
    pc.db(|db| staff::save_account(db, actor, &input))
}

#[test]
#[ignore = "needs Node and PostgreSQL; see server/README.md"]
fn a_branch_has_a_manager_and_its_own_staff() {
    let (service, a, _) = connected();
    let b = a.branch_with_manager(&service.url);
    let amina = &b.owner;

    // She is in charge of her branch and its computer, and of nothing else.
    let may = b.db(|db| context::my_permissions(db, amina).unwrap());
    assert!(!may.is_owner && may.in_charge && may.business_wide.is_empty());
    assert!(may.any.iter().any(|code| code == "role.assign"));
    assert!(b.db(|db| recovery::new_code(db, amina)).is_ok());
    let today = b.db(|db| context::my_permissions(db, amina).unwrap().today);
    assert!(all_branches(&b.store, amina, &b.client, &today, &today).is_err());
    assert!(open_branch(&b.store, amina, &new_branch("X2", "X", "X", "xxx")).is_err());
    assert!(invite_person(&b.store, amina, None, &a.branch).is_err());

    // She adds a seller, who signs in on the same phone. The owner sees him.
    let (seller, manager) = (role(&b, "Seller"), role(&b, staff::BRANCH_MANAGER));
    let juma = hire(&b, "TWO-001", "Juma Ali", Some(&b.branch));
    let made = give(
        &b,
        amina,
        &juma,
        "juma",
        Some("a temporary one"),
        &[(&seller, None)],
    )
    .unwrap();
    let first = Identity::new(Mutex::new(open(&b.dir))).unwrap();
    assert!(
        first
            .login("juma", "a temporary one".to_owned().into())
            .unwrap()
            .must_change_password
    );
    first
        .change_password(
            "a temporary one".to_owned().into(),
            PASSWORD.to_owned().into(),
        )
        .unwrap();
    assert_eq!(
        made.roles[0].branch_id.as_deref(),
        Some(&b.branch[..]),
        "only in her branch"
    );
    let juma_here = enter(&b.dir, "juma").unwrap();
    assert!(
        !b.db(|db| context::my_permissions(db, &juma_here).unwrap())
            .in_charge
    );
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(account(&a, &a.owner, "juma").unwrap().roles, made.roles);

    // She cannot make another manager, reach beyond her branch, or change the owner's staff.
    let denied = |result: Result<staff::Account, OpsError>| {
        assert!(matches!(result, Err(OpsError::Denied { .. })), "{result:?}")
    };
    denied(give(&b, amina, &juma, "juma", None, &[(&manager, None)]));
    denied(give(
        &b,
        amina,
        &juma,
        "juma",
        None,
        &[(&seller, Some(&a.branch))],
    ));
    let neema = hire(&a, "EMP-900", "Neema Said", None);
    give(
        &a,
        &a.owner,
        &neema,
        "neema",
        Some(PASSWORD),
        &[(&seller, None)],
    )
    .unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    denied(give(&b, amina, &neema, "neema", None, &[(&seller, None)]));
    assert!(account(&b, amina, "neema").is_none(), "not one of hers");
    assert!(account(&a, &a.owner, "neema").is_some());

    // A role that the owner takes away is gone in the branch too, and stays gone.
    let clerk = role(&a, "Inventory Clerk");
    give(
        &a,
        &a.owner,
        &juma,
        "juma",
        None,
        &[(&clerk, Some(&b.branch))],
    )
    .unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    let held = account(&b, amina, "juma").unwrap().roles;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].role_name, "Inventory Clerk");
    assert_eq!(
        a.count("SELECT count(*) FROM sync_exception")
            + b.count("SELECT count(*) FROM sync_exception"),
        0
    );

    // The notice board: from the owner to the branch and back to nobody else.
    let notice = |text: &str, branch: Option<&str>, employee: Option<&str>| NoticeInput {
        text: text.into(),
        branch_id: branch.map(str::to_owned),
        employee_id: employee.map(str::to_owned),
        shown_until: None,
    };
    let reads = |pc: &Pc, who: &Actor| -> Vec<String> {
        pc.db(|db| notices::list(db, who).unwrap())
            .into_iter()
            .map(|n| n.text)
            .collect()
    };
    for (id, input) in [
        ("notice-01", notice("To all", None, None)),
        ("notice-02", notice("To the branch", Some(&b.branch), None)),
        ("notice-03", notice("To Juma", None, Some(&juma))),
        ("notice-04", notice("To Neema", None, Some(&neema))),
    ] {
        a.db(|db| notices::post(db, &a.owner, id, &input).unwrap());
    }
    let hers = notice("From Amina", Some(&b.branch), None);
    b.db(|db| notices::post(db, amina, "notice-05", &hers).unwrap());
    a.sync().unwrap();
    b.sync().unwrap();
    a.sync().unwrap();
    let mut here = reads(&b, &juma_here);
    here.sort();
    assert_eq!(here, ["From Amina", "To Juma", "To all", "To the branch"]);
    assert!(!reads(&b, amina).contains(&"To Neema".to_owned()));
    assert_eq!(reads(&a, &a.owner).len(), 5);
    // The owner takes her notice down, and it goes from her phone too.
    let board = a.db(|db| notices::list(db, &a.owner).unwrap());
    let from_her = board.iter().find(|n| n.text == "From Amina").unwrap();
    assert_eq!(from_her.posted_by, "Amina Juma");
    a.db(|db| notices::remove(db, &a.owner, &from_her.id).unwrap());
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(reads(&b, amina).len(), 3);
    assert_eq!(
        a.count("SELECT count(*) FROM sync_exception")
            + b.count("SELECT count(*) FROM sync_exception"),
        0
    );

    // Amina forgets her password. Only the owner can help, from afar.
    let person = account(&a, &a.owner, "amina").unwrap().user_id;
    let again = invite_person(&a.store, &a.owner, Some(&person), &b.branch).unwrap();
    a.sync().unwrap();
    let new_device = tempfile::tempdir().unwrap();
    let request = JoinRequest {
        server_url: &service.url,
        code: &again.code,
        password: PASSWORD,
    };
    let wrong = join(
        &Mutex::new(open(&new_device)),
        &client(&service.url, 9, &b.faults),
        &request,
    );
    assert!(matches!(wrong, Err(SyncError::Refused { code, .. }) if code == "wrong_place"));
    assert_eq!(
        accept(&b.store, &b.client, &again.code, "another long password").unwrap(),
        "amina"
    );
    assert!(enter(&b.dir, "amina").is_none(), "the old password is gone");

    // The owner sends a new manager, who takes charge of the phone.
    let zawadi = hire(&a, "EMP-901", "Zawadi Ally", Some(&b.branch));
    let made = give(
        &a,
        &a.owner,
        &zawadi,
        "zawadi",
        None,
        &[(&manager, Some(&b.branch))],
    )
    .unwrap();
    assert!(!made.has_password);
    let invitation = invite_person(&a.store, &a.owner, Some(&made.user_id), &b.branch).unwrap();
    a.sync().unwrap();
    accept(&b.store, &b.client, &invitation.code, PASSWORD).unwrap();
    let zawadi = enter(&b.dir, "zawadi").unwrap();
    assert!(
        b.db(|db| context::my_permissions(db, &zawadi).unwrap())
            .in_charge
    );
    assert!(
        !b.db(|db| context::my_permissions(db, amina).unwrap())
            .in_charge
    );

    // The recovery code of this phone lets its manager back in, never the owner.
    let code = b.db(|db| recovery::new_code(db, &zawadi)).unwrap();
    b.db(|db| recovery::confirm_code(db, &zawadi, &code.id, &code.code))
        .unwrap();
    b.db(|db| recovery::reset_owner_password(db, &code.code, "her new long password"))
        .unwrap();
    assert!(enter(&b.dir, "zawadi").is_none());
    assert!(enter(&b.dir, "owner").is_none());
    let her = Identity::new(Mutex::new(open(&b.dir))).unwrap();
    her.login("zawadi", "her new long password".to_owned().into())
        .unwrap();

    // The owner lets someone go whom the branch hired. It counts there at once.
    a.db(|db| {
        db.transaction(|tx| -> Result<(), OpsError> {
            tx.execute(
                "UPDATE app_user SET status='disabled' WHERE login='juma'",
                [],
            )?;
            tx.execute("UPDATE employee SET status='inactive' WHERE id=?1", [&juma])?;
            Ok(())
        })
    })
    .unwrap();
    assert!(enter(&b.dir, "juma").is_some());
    a.sync().unwrap();
    assert_eq!(b.sync().unwrap().conflicts, 0);
    assert!(enter(&b.dir, "juma").is_none());
    for pc in [&a, &b] {
        pc.assert_sound();
    }
}
