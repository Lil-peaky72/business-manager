//! A real encrypted database with a registered owner, plus helpers that add
//! staff accounts the way a future staff sign-in would see them.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::{Identity, Registration};
use business_manager_operations::catalog::{
    self, CategoryInput, ProductInput, ProductUnitInput, UnitInput,
};
use business_manager_operations::context;
use business_manager_operations::locations::{self, LocationInput};
use business_manager_operations::money::{self, RecordInput, RecordType};
use business_manager_operations::stock::{
    self, BalanceFilter, DocumentInput, DocumentType, LineInput,
};

/// Expects a particular refusal.
#[macro_export]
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

pub const KEY: [u8; 32] = [0x17; 32];
const PASSWORD: &str = "correct horse battery";

pub struct World {
    pub dir: tempfile::TempDir,
    pub db: Database,
    pub owner: Actor,
}

pub fn path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("business.db")
}

pub fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::new(Mutex::new(Database::open(path(&dir), &KEY).unwrap())).unwrap();
    identity
        .register(Registration {
            business_name: "Test Traders".into(),
            owner_name: "Test Owner".into(),
            login: "owner".into(),
            password: PASSWORD.to_owned().into(),
        })
        .unwrap();
    identity.login("owner", PASSWORD.to_owned().into()).unwrap();
    let owner = identity.require_actor().unwrap();
    drop(identity);
    let db = Database::open(path(&dir), &KEY).unwrap();
    World { dir, db, owner }
}

impl World {
    /// Adds an active staff user holding one role, optionally limited to a branch.
    pub fn staff(&mut self, name: &str, role: &str, branch: Option<&str>) -> Actor {
        let business = self.owner.business_id.clone();
        let user = format!("user-{name}");
        self.db
            .transaction(|tx| {
                tx.execute(
                    "INSERT INTO app_user(id,business_id,login,display_name,password_hash,created_at,updated_at)
                     VALUES (?1,?2,?1,?3,'not-a-real-hash','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
                    [&user, &business, &name.to_owned()],
                )?;
                tx.execute(
                    "INSERT INTO user_role(id,business_id,user_id,role_id,scope_branch_id,created_at)
                     SELECT ?1,?2,?3,id,?5,'2026-01-01T00:00:00Z' FROM role WHERE business_id=?2 AND name=?4",
                    rusqlite::params![format!("assign-{name}"), business, user, role, branch],
                )?;
                Ok::<_, rusqlite::Error>(())
            })
            .unwrap();
        Actor {
            business_id: self.owner.business_id.clone(),
            user_id: user,
            session_id: format!("session-{name}"),
            is_owner: false,
        }
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.db
            .read(|c| c.query_row(sql, [], |r| r.get(0)))
            .unwrap()
    }

    pub fn audit_count(&self, action: &str) -> i64 {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM audit_log WHERE action=?1",
                    [action],
                    |r| r.get(0),
                )
            })
            .unwrap()
    }

    pub fn main_branch(&mut self) -> String {
        locations::list_branches(&self.db, &self.owner).unwrap()[0]
            .id
            .clone()
    }

    pub fn location(&mut self, branch: &str, name: &str) -> String {
        locations::create_location(
            &mut self.db,
            &self.owner,
            &LocationInput {
                branch_id: branch.to_owned(),
                kind: "warehouse".into(),
                name: name.to_owned(),
                address: None,
                notes: None,
            },
        )
        .unwrap()
        .id
    }

    /// A product counted in pieces with a carton of 24. Returns
    /// (product id, piece unit, carton unit).
    pub fn product(&mut self, sku: &str) -> (String, String, String) {
        let units = catalog::list_units(&self.db, &self.owner).unwrap();
        let unit = |world: &mut World, name: &str, symbol: &str| {
            units
                .iter()
                .find(|u| u.name == name)
                .map(|u| u.id.clone())
                .unwrap_or_else(|| {
                    catalog::create_unit(
                        &mut world.db,
                        &world.owner,
                        &UnitInput {
                            name: name.into(),
                            symbol: symbol.into(),
                        },
                    )
                    .unwrap()
                    .id
                })
        };
        let piece = unit(self, "Piece", "pc");
        let carton = unit(self, "Carton", "ctn");
        let product = catalog::create_product(
            &mut self.db,
            &self.owner,
            &ProductInput {
                sku: sku.into(),
                name: format!("Product {sku}"),
                description: None,
                category_id: None,
                base_unit_id: piece,
                qty_scale: 0,
                reorder_level: None,
                barcode: None,
            },
        )
        .unwrap();
        let detail = catalog::add_product_unit(
            &mut self.db,
            &self.owner,
            &product.product.id,
            &ProductUnitInput {
                unit_id: carton,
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
        (product.product.id, base, carton)
    }

    /// The branch's usual account of a kind.
    pub fn account(&self, branch: &str, kind: &str) -> String {
        money::list_accounts(&self.db, &self.owner)
            .unwrap()
            .into_iter()
            .find(|a| a.branch_id == branch && a.kind == kind && a.is_default)
            .unwrap()
            .id
    }

    /// Puts opening cash in a branch.
    pub fn fund(&mut self, branch: &str, amount: &str) {
        let account_id = self.account(branch, "cash");
        money::create_record(
            &mut self.db,
            &self.owner,
            &format!("fund-{branch}"),
            &RecordInput {
                doc_type: RecordType::Opening,
                account_id,
                to_account_id: None,
                category_id: None,
                amount: amount.into(),
                payee: None,
                reference: None,
                note: None,
                post_now: false,
            },
        )
        .unwrap();
    }

    pub fn category(&mut self, name: &str, parent: Option<&str>) -> String {
        catalog::create_category(
            &mut self.db,
            &self.owner,
            &CategoryInput {
                name: name.into(),
                parent_id: parent.map(str::to_owned),
            },
        )
        .unwrap()
        .id
    }

    /// On hand in base units at one location.
    pub fn on_hand(&self, location: &str, product: &str) -> String {
        stock::list_balances(
            &self.db,
            &self.owner,
            &BalanceFilter {
                location_id: Some(location.to_owned()),
                ..Default::default()
            },
        )
        .unwrap()
        .items
        .into_iter()
        .find(|b| b.product_id == product)
        .map_or_else(|| "0".to_owned(), |b| b.on_hand)
    }

    pub fn assert_ledger_sound(&mut self) {
        let business = self.owner.business_id.clone();
        let mismatches = self
            .db
            .read(|c| stock::balance_mismatches(c, &business))
            .unwrap();
        assert_eq!(mismatches, 0, "balance projection differs from the ledger");
        let broken = self
            .db
            .read(|c| business_manager_operations::audit::verify_chain(c, &business))
            .unwrap();
        assert_eq!(broken, None, "audit hash chain is broken");
        assert!(self.db.integrity_check().unwrap().is_clean());
        let failed: Vec<_> = self
            .db
            .read(|c| business_manager_operations::integrity::record_checks(c, &business))
            .unwrap()
            .into_iter()
            .filter(|check| !check.ok)
            .collect();
        assert!(failed.is_empty(), "records disagree: {failed:?}");
        let _ = context::my_permissions(&self.db, &self.owner).unwrap();
    }
}

pub fn line(product_unit_id: &str, quantity: &str) -> LineInput {
    LineInput {
        product_unit_id: product_unit_id.to_owned(),
        quantity: quantity.to_owned(),
        unit_cost: None,
        direction: None,
    }
}

pub fn adjust(product_unit_id: &str, quantity: &str, direction: &str) -> LineInput {
    LineInput {
        direction: Some(direction.to_owned()),
        ..line(product_unit_id, quantity)
    }
}

pub fn document(doc_type: DocumentType, location: &str, lines: Vec<LineInput>) -> DocumentInput {
    DocumentInput {
        doc_type,
        location_id: location.to_owned(),
        supplier_name: None,
        reference: None,
        reason: matches!(doc_type, DocumentType::Adjustment).then(|| "Damaged".to_owned()),
        lines,
        post_now: false,
        counted_as_of: None,
    }
}
