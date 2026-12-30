//! Staff accounts: the business adds people, gives them roles, and they sign in.

use std::sync::Mutex;

use bm_core::actor::{Actor, ActorError, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::staff::{
    Account, AccountInput, RoleChoice, list_accounts, save_account,
};
use business_manager_identity::*;
use business_manager_operations::{OpsError, context, locations};

const KEY: [u8; 32] = [0x42; 32];
const OWNER: &str = "correct horse battery";
const FIRST: &str = "temporary words 1";
const OWN: &str = "my own long password";

struct Shop {
    dir: tempfile::TempDir,
    service: Identity<Mutex<Database>>,
    owner: Actor,
}

fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("business.db"), &KEY).unwrap();
    let service = Identity::new(Mutex::new(db)).unwrap();
    service
        .register(Registration {
            business_name: "Test Traders".into(),
            owner_name: "Test Owner".into(),
            login: "owner".into(),
            password: OWNER.to_owned().into(),
        })
        .unwrap();
    service.login("owner", OWNER.to_owned().into()).unwrap();
    let owner = service.require_actor().unwrap();
    Shop {
        dir,
        service,
        owner,
    }
}

impl Shop {
    fn db(&self) -> Database {
        Database::open(self.dir.path().join("business.db"), &KEY).unwrap()
    }
    fn text(&self, sql: &str, key: &str) -> String {
        self.db()
            .read(|c| c.query_row(sql, [key], |r| r.get(0)))
            .unwrap()
    }
    fn role(&self, name: &str) -> String {
        self.text("SELECT id FROM role WHERE name=?1", name)
    }
    fn employee(&self, id: &str) -> String {
        self.db()
            .transaction(|tx| {
                tx.execute(
                    "INSERT INTO employee(id,business_id,employee_number,full_name,status,created_at,updated_at)
                     VALUES (?1,?2,?1,'Employee '||?1,'active','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
                    [id, &self.owner.business_id],
                )
            })
            .unwrap();
        id.to_owned()
    }
    fn input(
        &self,
        employee: &str,
        login: &str,
        password: Option<&str>,
        roles: &[&str],
    ) -> AccountInput {
        AccountInput {
            employee_id: employee.into(),
            login: login.into(),
            temporary_password: password.map(|p| p.to_owned().into()),
            roles: roles
                .iter()
                .map(|r| RoleChoice {
                    role_id: self.role(r),
                    branch_id: None,
                })
                .collect(),
        }
    }
    fn add(&self, employee: &str, login: &str, roles: &[&str]) -> Account {
        self.employee(employee);
        save_account(
            &mut self.db(),
            &self.owner,
            &self.input(employee, login, Some(FIRST), roles),
        )
        .unwrap()
    }
    /// Signs in, replaces the temporary password and returns who acts.
    fn first_day(&self, login: &str) -> Actor {
        assert!(
            self.service
                .login(login, FIRST.to_owned().into())
                .unwrap()
                .must_change_password
        );
        self.service
            .change_password(FIRST.to_owned().into(), OWN.to_owned().into())
            .unwrap();
        self.service.require_actor().unwrap()
    }
}

#[test]
fn an_employee_signs_in_with_the_roles_the_business_gave() {
    let s = shop();
    let account = s.add("E1", "Amina.Juma", &["Seller"]);
    assert_eq!(
        (
            account.login.as_str(),
            account.active,
            account.must_change_password
        ),
        ("amina.juma", true, true)
    );
    assert_eq!(account.roles[0].role_name, "Seller");

    // The temporary password opens only the form that replaces it.
    let info = s
        .service
        .login("amina.juma", FIRST.to_owned().into())
        .unwrap();
    assert!(!info.is_owner && info.must_change_password);
    assert!(matches!(
        s.service.require_actor(),
        Err(ActorError::NotAuthenticated)
    ));
    assert!(s.service.current_session().unwrap().must_change_password);
    for (now, new) in [("wrong password 12", OWN), (FIRST, "short"), (FIRST, FIRST)] {
        assert!(
            s.service
                .change_password(now.to_owned().into(), new.to_owned().into())
                .is_err()
        );
    }
    let info = s
        .service
        .change_password(FIRST.to_owned().into(), OWN.to_owned().into())
        .unwrap();
    assert!(!info.must_change_password);
    let amina = s.service.require_actor().unwrap();
    assert!(!amina.is_owner);
    let can = context::my_permissions(&s.db(), &amina).unwrap();
    assert!(
        can.any.contains(&"sale.create".to_owned()) && !can.any.contains(&"role.assign".to_owned())
    );
    assert!(
        s.service
            .login("amina.juma", FIRST.to_owned().into())
            .is_err()
    );
    s.service
        .login("amina.juma", OWN.to_owned().into())
        .unwrap();
    let seen = &list_accounts(&s.db(), &s.owner).unwrap()[0];
    assert!(seen.last_sign_in_at.is_some() && !seen.must_change_password);

    // Nothing secret reaches the history.
    let leaked: i64 = s.db().read(|c| c.query_row(
        "SELECT count(*) FROM audit_log WHERE after_json LIKE '%temporary words%' OR after_json LIKE '%argon2%'", [], |r| r.get(0))).unwrap();
    assert_eq!(leaked, 0);
}

#[test]
fn changes_take_effect_at_once() {
    let s = shop();
    s.add("E1", "amina", &["Seller"]);
    let amina = s.first_day("amina");
    // New roles apply to the open session.
    save_account(
        &mut s.db(),
        &s.owner,
        &s.input("E1", "amina", None, &["Cashier"]),
    )
    .unwrap();
    assert!(
        !context::my_permissions(&s.db(), &amina)
            .unwrap()
            .any
            .contains(&"sale.create".to_owned())
    );
    // A new temporary password ends it.
    save_account(
        &mut s.db(),
        &s.owner,
        &s.input("E1", "amina", Some("another first one"), &["Cashier"]),
    )
    .unwrap();
    assert!(s.service.require_actor().is_err());
    assert!(s.service.login("amina", OWN.to_owned().into()).is_err());
    assert!(
        s.service
            .login("amina", "another first one".to_owned().into())
            .unwrap()
            .must_change_password
    );

    // Someone who left cannot sign in, and cannot be given an account.
    s.db()
        .transaction(|tx| tx.execute("UPDATE employee SET status='inactive' WHERE id='E1'", []))
        .unwrap();
    assert!(
        s.service
            .login("amina", "another first one".to_owned().into())
            .is_err()
    );
    assert!(matches!(
        save_account(
            &mut s.db(),
            &s.owner,
            &s.input("E1", "amina", None, &["Seller"])
        ),
        Err(OpsError::Conflict(_))
    ));
}

#[test]
fn mistakes_are_explained_and_change_nothing() {
    let s = shop();
    s.add("E1", "amina", &["Seller"]);
    s.employee("E2");
    let field = |input: &AccountInput| match save_account(&mut s.db(), &s.owner, input) {
        Err(OpsError::Invalid { field, .. }) => field,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        field(&s.input("E2", "amina", Some(FIRST), &["Seller"])),
        "login"
    );
    assert_eq!(
        field(&s.input("E2", "OWNER", Some(FIRST), &["Seller"])),
        "login"
    );
    assert_eq!(
        field(&s.input("E2", "a b", Some(FIRST), &["Seller"])),
        "login"
    );
    assert_eq!(
        field(&s.input("E2", "said", Some("short"), &["Seller"])),
        "temporaryPassword"
    );
    assert_eq!(
        field(&s.input("E2", "said", None, &["Seller"])),
        "temporaryPassword"
    );
    assert_eq!(field(&s.input("E2", "said", Some(FIRST), &[])), "roles");
    assert_eq!(
        field(&s.input("E2", "said", Some(FIRST), &["Owner"])),
        "roles"
    );
    assert!(matches!(
        save_account(
            &mut s.db(),
            &s.owner,
            &s.input("nobody", "said", Some(FIRST), &["Seller"])
        ),
        Err(OpsError::NotFound(_))
    ));
    assert_eq!(list_accounts(&s.db(), &s.owner).unwrap().len(), 1);
}

#[test]
fn someone_trusted_with_staff_cannot_raise_anyone_above_themselves() {
    let s = shop();
    let assign = |role: &str, code: &str| {
        let role = s.role(role);
        s.db()
            .transaction(|tx| {
                tx.execute(
            "INSERT INTO role_permission(business_id,role_id,permission_code) VALUES (?1,?2,?3)",
            [&s.owner.business_id, &role, &code.to_owned()])
            })
            .unwrap();
    };
    s.add("E1", "neema", &["Store Manager"]);
    s.add("E2", "amina", &["Seller"]);
    let neema = s.first_day("neema");
    assert!(matches!(
        list_accounts(&s.db(), &neema),
        Err(OpsError::Denied { .. })
    ));
    assign("Store Manager", "role.assign");
    s.employee("E3");
    // The seller role may hold something the manager lacks, so make one that does not.
    let within: bool = s.db().read(|c| c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM role_permission a JOIN role r ON r.id=a.role_id AND r.name='Seller'
          WHERE a.permission_code NOT IN (SELECT permission_code FROM role_permission b JOIN role q ON q.id=b.role_id AND q.name='Store Manager'))",
        [], |r| r.get(0))).unwrap();
    assert!(
        within,
        "this test needs a manager who can do everything a seller can"
    );
    save_account(
        &mut s.db(),
        &neema,
        &s.input("E3", "said", Some(FIRST), &["Seller"]),
    )
    .unwrap();

    // Not a stronger role, not a stronger person, not the manager's own account.
    assign("Cashier", "role.create");
    assert!(matches!(
        save_account(
            &mut s.db(),
            &neema,
            &s.input("E3", "said", None, &["Cashier"])
        ),
        Err(OpsError::Denied { .. })
    ));
    save_account(
        &mut s.db(),
        &s.owner,
        &s.input("E2", "amina", None, &["Cashier"]),
    )
    .unwrap();
    assert!(matches!(
        save_account(
            &mut s.db(),
            &neema,
            &s.input("E2", "amina", Some("take her account"), &["Seller"])
        ),
        Err(OpsError::Denied { .. })
    ));
    assert!(matches!(
        save_account(
            &mut s.db(),
            &neema,
            &s.input("E1", "neema", None, &["Seller"])
        ),
        Err(OpsError::Conflict(_))
    ));
}

#[test]
fn a_role_can_be_limited_to_one_branch() {
    let s = shop();
    let two = locations::create_branch(&mut s.db(), &s.owner, "TWO", "Second")
        .unwrap()
        .id;
    s.employee("E1");
    let role = s.role("Seller");
    let choice = |branch: Option<&String>| RoleChoice {
        role_id: role.clone(),
        branch_id: branch.cloned(),
    };
    let mut input = s.input("E1", "amina", Some(FIRST), &[]);
    input.roles = vec![choice(Some(&two)), choice(Some(&two))];
    let account = save_account(&mut s.db(), &s.owner, &input).unwrap();
    assert_eq!(account.roles.len(), 1);
    assert_eq!(account.roles[0].branch_name.as_deref(), Some("Second"));
    let amina = s.first_day("amina");
    let can = context::my_permissions(&s.db(), &amina).unwrap();
    assert!(!can.any.is_empty() && can.business_wide.is_empty());
    // The whole business includes that branch.
    input.temporary_password = None;
    input.roles = vec![choice(Some(&two)), choice(None)];
    assert_eq!(
        save_account(&mut s.db(), &s.owner, &input)
            .unwrap()
            .roles
            .len(),
        1
    );
}
