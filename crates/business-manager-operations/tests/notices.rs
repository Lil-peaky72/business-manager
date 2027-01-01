//! The notice board: who may write to whom, and who reads what.
mod common;

use bm_core::actor::Actor;
use business_manager_operations::notices::{self, Audience, NoticeInput};
use business_manager_operations::{OpsError, locations};
use common::{World, world};

fn to_all(text: &str) -> NoticeInput {
    NoticeInput {
        text: text.into(),
        branch_id: None,
        employee_id: None,
        shown_until: None,
    }
}

fn to_branch(text: &str, branch: &str) -> NoticeInput {
    NoticeInput {
        branch_id: Some(branch.into()),
        ..to_all(text)
    }
}

fn to_employee(text: &str, employee: &str) -> NoticeInput {
    NoticeInput {
        employee_id: Some(employee.into()),
        ..to_all(text)
    }
}

/// Someone who works at a branch (`None` is the main shop) and signs in.
fn employee(w: &mut World, name: &str, role: &str, branch: Option<&str>) -> (Actor, String) {
    let actor = w.staff(name, role, branch);
    let id = format!("employee-{name}");
    w.db.transaction(|tx| {
        tx.execute(
            "INSERT INTO employee(id,business_id,employee_number,full_name,home_branch_id,linked_user_id,status,created_at,updated_at)
             VALUES (?1,?2,?1,?3,?4,?5,'active','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
            rusqlite::params![id, actor.business_id, name, branch, actor.user_id],
        )
    })
    .unwrap();
    (actor, id)
}

fn read(w: &World, who: &Actor) -> Vec<String> {
    notices::list(&w.db, who)
        .unwrap()
        .into_iter()
        .map(|n| n.text)
        .collect()
}

#[test]
fn everyone_reads_only_what_is_meant_for_them() {
    let mut w = world();
    let owner = w.owner.clone();
    let main = w.main_branch();
    let arusha = locations::create_branch(&mut w.db, &owner, "ARUSHA", "Arusha")
        .unwrap()
        .id;
    // The manager of a branch may write there, like the role the program makes.
    w.db.transaction(|tx| {
        tx.execute_batch(
            "INSERT INTO role(id,business_id,name,is_system,created_at) SELECT 'r-m',id,'Branch Manager',0,'2026-01-01T00:00:00Z' FROM business;
             INSERT INTO role_permission(business_id,role_id,permission_code) SELECT id,'r-m','notice.post' FROM business;",
        )
    })
    .unwrap();
    let (amina, _) = employee(&mut w, "Amina", "Branch Manager", Some(&arusha));
    let (juma, juma_id) = employee(&mut w, "Juma", "Seller", Some(&arusha));
    let (neema, neema_id) = employee(&mut w, "Neema", "Seller", None);

    let mut post = |id: &str, who: &Actor, input: &NoticeInput| {
        notices::post(&mut w.db, who, &format!("notice-{id}"), input)
    };
    post(
        "1",
        &owner,
        &to_all("We close at 4 on Friday.\r\nThank you."),
    )
    .unwrap();
    post("2", &owner, &to_branch("Count the stock today.", &arusha)).unwrap();
    post("3", &owner, &to_branch("The main shop opens at 7.", &main)).unwrap();
    post("4", &owner, &to_employee("Call me, Juma.", &juma_id)).unwrap();
    post("5", &amina, &to_branch("Meeting at 5.", &arusha)).unwrap();

    assert_eq!(read(&w, &owner).len(), 5);
    assert_eq!(
        read(&w, &neema),
        [
            "The main shop opens at 7.",
            "We close at 4 on Friday.\nThank you."
        ]
    );
    let for_juma = notices::list(&w.db, &juma).unwrap();
    assert_eq!(for_juma.len(), 4);
    assert!(for_juma.iter().all(|n| !n.may_remove));
    let personal = for_juma.iter().find(|n| n.for_me).unwrap();
    assert_eq!(
        (personal.audience, &personal.posted_by[..]),
        (Audience::Employee, "Test Owner")
    );
    // The manager also reads what the owner told the people of the branch.
    assert_eq!(read(&w, &amina).len(), 4);

    // A manager writes only to that branch and its people; a seller to nobody.
    let may = notices::audiences(&w.db, &amina).unwrap();
    assert!(!may.whole_business);
    assert_eq!(may.branches.len(), 1);
    assert_eq!(
        may.employees
            .iter()
            .map(|e| &e.name[..])
            .collect::<Vec<_>>(),
        ["Amina", "Juma"]
    );
    let all = notices::audiences(&w.db, &owner).unwrap();
    assert!(all.whole_business);
    assert_eq!((all.branches.len(), all.employees.len()), (2, 3));
    let mut post = |id: &str, who: &Actor, input: &NoticeInput| {
        notices::post(&mut w.db, who, &format!("notice-{id}"), input)
    };
    refused!(post("6", &amina, &to_all("x")), OpsError::Denied { .. });
    refused!(
        post("7", &amina, &to_branch("x", &main)),
        OpsError::Denied { .. }
    );
    refused!(
        post("8", &amina, &to_employee("x", &neema_id)),
        OpsError::Denied { .. }
    );
    refused!(
        post("9", &juma, &to_branch("x", &arusha)),
        OpsError::Denied { .. }
    );
    refused!(notices::audiences(&w.db, &juma), OpsError::Denied { .. });
}

#[test]
fn a_notice_ends_or_is_taken_down() {
    let mut w = world();
    let owner = w.owner.clone();
    let (neema, neema_id) = employee(&mut w, "Neema", "Seller", None);
    let today = business_manager_operations::context::my_permissions(&w.db, &owner)
        .unwrap()
        .today;
    let until = |day: &str| NoticeInput {
        shown_until: Some(day.into()),
        ..to_all("Only today.")
    };
    notices::post(&mut w.db, &owner, "notice-today", &until(&today)).unwrap();
    // Pressing the button twice posts once.
    notices::post(&mut w.db, &owner, "notice-today", &until(&today)).unwrap();
    assert_eq!(read(&w, &neema), ["Only today."]);
    refused!(
        notices::post(&mut w.db, &owner, "notice-past", &until("2020-01-01")),
        OpsError::Invalid { .. }
    );
    refused!(
        notices::post(&mut w.db, &owner, "notice-empty", &to_all(" \n ")),
        OpsError::Invalid { .. }
    );
    refused!(
        notices::post(&mut w.db, &owner, "notice-long", &to_all(&"a".repeat(601))),
        OpsError::Invalid { .. }
    );

    let id = notices::list(&w.db, &owner).unwrap()[0].id.clone();
    refused!(
        notices::remove(&mut w.db, &neema, &id),
        OpsError::Denied { .. }
    );
    assert!(notices::remove(&mut w.db, &owner, &id).unwrap().is_empty());
    refused!(
        notices::remove(&mut w.db, &owner, &id),
        OpsError::NotFound("notice")
    );
    assert!(read(&w, &neema).is_empty());
    assert_eq!(w.count("SELECT count(*) FROM notice"), 1);
    assert_eq!(
        (
            w.audit_count("notice.posted"),
            w.audit_count("notice.removed")
        ),
        (1, 1)
    );

    // Nobody reads a notice to someone who cannot sign in.
    w.db.transaction(|tx| {
        tx.execute(
            "UPDATE app_user SET status='disabled' WHERE id='user-Neema'",
            [],
        )
    })
    .unwrap();
    refused!(
        notices::post(
            &mut w.db,
            &owner,
            "notice-neema",
            &to_employee("Call me.", &neema_id)
        ),
        OpsError::Invalid { .. }
    );
}
