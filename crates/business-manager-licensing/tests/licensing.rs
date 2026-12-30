//! From the customer's request, through the vendor's real tool, back to the app.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::{Identity, Registration};
use business_manager_licensing::installed::{
    self, activation_request, import_licence, licence_status,
};
use business_manager_licensing::{State, TrustedKeys};
use business_manager_operations::{OpsError, locations, reports};
use ed25519_dalek::SigningKey;

const KEY: [u8; 32] = [0x44; 32];
const PASSWORD: &str = "correct horse battery";

struct Shop {
    _dir: tempfile::TempDir,
    db: Database,
    owner: Actor,
    device: SigningKey,
}

fn shop(seed: u8) -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("business.db");
    let identity = Identity::new(Mutex::new(Database::open(&path, &KEY).unwrap())).unwrap();
    identity
        .register(Registration {
            business_name: format!("Shop {seed}"),
            owner_name: "Owner".into(),
            login: "owner".into(),
            password: PASSWORD.to_owned().into(),
        })
        .unwrap();
    identity.login("owner", PASSWORD.to_owned().into()).unwrap();
    let owner = identity.require_actor().unwrap();
    drop(identity);
    Shop {
        db: Database::open(&path, &KEY).unwrap(),
        _dir: dir,
        owner,
        device: SigningKey::from_bytes(&[seed; 32]),
    }
}

/// Runs the vendor's program the way a person would.
fn tool(folder: &Path, args: &[&str]) -> Result<String, String> {
    let done = Command::new(env!("CARGO_BIN_EXE_licence"))
        .args(args)
        .current_dir(folder)
        .env("BM_LICENCE_PASSPHRASE", "a long vendor passphrase")
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().trim().to_owned();
    if done.status.success() {
        Ok(text(done.stdout))
    } else {
        Err(text(done.stderr))
    }
}

#[test]
fn a_licence_goes_from_request_to_revocation_without_touching_the_records() {
    let vendor = tempfile::tempdir().unwrap();
    let v = vendor.path();
    let mut s = shop(1);
    tool(v, &["keygen", "vendor.key"]).unwrap();
    assert!(
        tool(v, &["keygen", "vendor.key"]).is_err(),
        "a key is never overwritten"
    );
    let sealed = std::fs::read_to_string(v.join("vendor.key")).unwrap();
    assert!(!sealed.contains("seed") && sealed.contains("salt"));
    let trusted = TrustedKeys::from_json(&tool(v, &["public", "vendor.key"]).unwrap()).unwrap();

    let status = |s: &Shop| licence_status(&s.db, &s.owner, &trusted, &s.device).unwrap();
    assert_eq!(status(&s).state, State::None);
    let request = activation_request(&s.db, &s.owner, &s.device, "0.1.0").unwrap();
    std::fs::write(v.join("request.txt"), &request).unwrap();
    let issue = [
        "issue",
        "vendor.key",
        "register.jsonl",
        "request.txt",
        "--edition",
        "standard",
        "--starts",
        "2026-01-01",
        "--ends",
        "2099-12-31",
        "--grace-days",
        "14",
        "--branches",
        "1",
        "--computers",
        "1",
    ];
    let first = tool(v, &issue).unwrap();
    assert!(tool(v, &issue).is_err(), "one licence per business");

    let now = import_licence(&mut s.db, &s.owner, &trusted, &s.device, &first).unwrap();
    assert_eq!(
        (now.state, now.over_limit.len(), now.closed),
        (State::Valid, 0, false)
    );
    let id = now.licence_id.unwrap();
    assert!(matches!(
        import_licence(&mut s.db, &s.owner, &trusted, &s.device, &first),
        Err(OpsError::Conflict(_))
    ));

    // Another business, another computer, or a version without keys cannot use it.
    let mut other = shop(2);
    assert!(matches!(
        import_licence(&mut other.db, &other.owner, &trusted, &other.device, &first),
        Err(OpsError::Invalid { .. })
    ));
    let copied = SigningKey::from_bytes(&[9; 32]);
    assert_eq!(
        licence_status(&s.db, &s.owner, &trusted, &copied)
            .unwrap()
            .state,
        State::OtherComputer
    );
    assert!(
        import_licence(
            &mut other.db,
            &other.owner,
            &TrustedKeys::default(),
            &other.device,
            &first
        )
        .is_err()
    );

    // Passing a limit is shown, and stops nothing.
    locations::create_branch(&mut s.db, &s.owner, "TWO", "Second").unwrap();
    assert_eq!(status(&s).over_limit, ["branches"]);
    let renewed = tool(
        v,
        &[
            "renew",
            "vendor.key",
            "register.jsonl",
            &id,
            "--branches",
            "3",
        ],
    )
    .unwrap();
    import_licence(&mut s.db, &s.owner, &trusted, &s.device, &renewed).unwrap();
    assert!(status(&s).over_limit.is_empty());

    // A second computer does not fit until the limit is raised.
    std::fs::write(v.join("second.txt"), {
        let second = SigningKey::from_bytes(&[5; 32]);
        let text = activation_request(&s.db, &s.owner, &second, "0.1.0").unwrap();
        let mut request = business_manager_licensing::read_request(&text).unwrap();
        request.device_id = "second".into();
        business_manager_licensing::write_request(&request, &second)
    })
    .unwrap();
    assert!(
        tool(
            v,
            &[
                "add-computer",
                "vendor.key",
                "register.jsonl",
                &id,
                "second.txt"
            ]
        )
        .is_err()
    );
    tool(
        v,
        &[
            "renew",
            "vendor.key",
            "register.jsonl",
            &id,
            "--computers",
            "2",
        ],
    )
    .unwrap();
    tool(
        v,
        &[
            "add-computer",
            "vendor.key",
            "register.jsonl",
            &id,
            "second.txt",
        ],
    )
    .unwrap();

    assert!(
        tool(v, &["revoke", "vendor.key", "register.jsonl", &id]).is_err(),
        "a reason is needed"
    );
    let revoked = tool(
        v,
        &[
            "revoke",
            "vendor.key",
            "register.jsonl",
            &id,
            "--reason",
            "Not paid",
        ],
    )
    .unwrap();
    import_licence(&mut s.db, &s.owner, &trusted, &s.device, &revoked).unwrap();
    assert_eq!(status(&s).state, State::Revoked);
    // An earlier text does not bring it back, and nothing was lost or locked.
    assert!(import_licence(&mut s.db, &s.owner, &trusted, &s.device, &renewed).is_err());
    assert!(
        tool(
            v,
            &[
                "resume",
                "vendor.key",
                "register.jsonl",
                &id,
                "--reason",
                "x"
            ]
        )
        .is_err()
    );
    assert_eq!(locations::list_branches(&s.db, &s.owner).unwrap().len(), 2);
    reports::export_report(
        &mut s.db,
        &s.owner,
        &reports::ReportRequest {
            kind: reports::ReportKind::StockOnHand,
            date_from: None,
            date_to: None,
            branch_id: None,
        },
    )
    .unwrap();
    assert!(
        s.db.transaction(|tx| tx.execute("DELETE FROM licence_file", []))
            .is_err()
    );

    let list = tool(v, &["list", "register.jsonl"]).unwrap();
    assert_eq!(list.lines().count(), 5);
    assert!(list.contains("Not paid") && !list.contains("Second"));
}

#[test]
fn a_clock_set_back_is_noticed_and_gains_nothing() {
    let vendor = tempfile::tempdir().unwrap();
    let v = vendor.path();
    let mut s = shop(3);
    tool(v, &["keygen", "k"]).unwrap();
    let trusted = TrustedKeys::from_json(&tool(v, &["public", "k"]).unwrap()).unwrap();
    std::fs::write(
        v.join("r"),
        activation_request(&s.db, &s.owner, &s.device, "0.1.0").unwrap(),
    )
    .unwrap();
    let text = tool(
        v,
        &[
            "issue",
            "k",
            "reg",
            "r",
            "--edition",
            "standard",
            "--starts",
            "2020-01-01",
            "--ends",
            "2098-06-30",
        ],
    )
    .unwrap();
    import_licence(&mut s.db, &s.owner, &trusted, &s.device, &text).unwrap();
    installed::note_today(&mut s.db).unwrap();
    let now = licence_status(&s.db, &s.owner, &trusted, &s.device).unwrap();
    assert_eq!((now.state, now.clock_set_back), (State::Valid, false));
    // This computer once saw a day after the licence ended.
    s.db.transaction(|tx| {
        tx.execute(
            "UPDATE app_meta SET value='2098-07-01' WHERE key='licence.latest_seen'",
            [],
        )
    })
    .unwrap();
    installed::note_today(&mut s.db).unwrap();
    let now = licence_status(&s.db, &s.owner, &trusted, &s.device).unwrap();
    assert_eq!((now.state, now.clock_set_back), (State::Expired, true));
}

#[test]
fn the_last_month_is_announced_daily_and_then_only_the_way_out_stays_open() {
    let vendor = tempfile::tempdir().unwrap();
    let v = vendor.path();
    let mut s = shop(4);
    tool(v, &["keygen", "k"]).unwrap();
    let trusted = TrustedKeys::from_json(&tool(v, &["public", "k"]).unwrap()).unwrap();
    let tell = |s: &Shop| installed::notice(&s.db, &s.owner, &trusted).unwrap();
    let day = |s: &Shop, offset: i64| -> String {
        s.db.read(|c| c.query_row("SELECT date('now',?1||' days')", [offset], |r| r.get(0)))
            .unwrap()
    };
    // Without a licence nothing closes and nobody is disturbed.
    assert!(!tell(&s).show && !tell(&s).closed);
    std::fs::write(
        v.join("r"),
        activation_request(&s.db, &s.owner, &s.device, "0.1.0").unwrap(),
    )
    .unwrap();
    let far = day(&s, 40);
    let text = tool(
        v,
        &[
            "issue",
            "k",
            "reg",
            "r",
            "--edition",
            "standard",
            "--starts",
            "2020-01-01",
            "--ends",
            &far,
        ],
    )
    .unwrap();
    let id = import_licence(&mut s.db, &s.owner, &trusted, &s.device, &text)
        .unwrap()
        .licence_id
        .unwrap();
    installed::note_today(&mut s.db).unwrap();
    assert_eq!((tell(&s).show, tell(&s).days_left), (false, Some(40)));

    // Twenty days and ten allowed after them: the last month has begun.
    let near = day(&s, 20);
    let text = tool(
        v,
        &[
            "renew",
            "k",
            "reg",
            &id,
            "--ends",
            &near,
            "--grace-days",
            "10",
        ],
    )
    .unwrap();
    let now = import_licence(&mut s.db, &s.owner, &trusted, &s.device, &text).unwrap();
    assert_eq!(now.closes_on, Some(day(&s, 30)));
    let notice = tell(&s);
    assert_eq!(
        (notice.show, notice.closed, notice.days_left),
        (true, false, Some(30))
    );
    installed::notice_seen(&mut s.db, &s.owner).unwrap();
    assert!(!tell(&s).show, "once a day is enough");
    let see = |s: &mut Shop, date: &str| {
        s.db.transaction(|tx| {
            tx.execute(
                "UPDATE app_meta SET value=?1 WHERE key='licence.latest_seen'",
                [date],
            )
        })
        .unwrap();
    };
    let tomorrow = day(&s, 1);
    see(&mut s, &tomorrow);
    assert!(tell(&s).show, "and again the next day");

    // The last day is open; the day after is not.
    let last = day(&s, 30);
    see(&mut s, &last);
    assert_eq!(
        (
            tell(&s).days_left,
            installed::is_closed(&s.db, &trusted).unwrap()
        ),
        (Some(0), false)
    );
    let after = day(&s, 31);
    see(&mut s, &after);
    assert!(tell(&s).closed && installed::is_closed(&s.db, &trusted).unwrap());
    // Setting the clock back does not reopen it, a new licence does.
    let longer = day(&s, 400);
    let text = tool(v, &["renew", "k", "reg", &id, "--ends", &longer]).unwrap();
    import_licence(&mut s.db, &s.owner, &trusted, &s.device, &text).unwrap();
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());

    // A clock that once ran years ahead is repaired by the vendor's signed date.
    see(&mut s, "2090-01-01");
    assert!(installed::is_closed(&s.db, &trusted).unwrap());
    let text = tool(v, &["renew", "k", "reg", &id]).unwrap();
    import_licence(&mut s.db, &s.owner, &trusted, &s.device, &text).unwrap();
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());

    // A replaced computer keeps working on the same licence.
    let other = SigningKey::from_bytes(&[8; 32]);
    let status = licence_status(&s.db, &s.owner, &trusted, &other).unwrap();
    assert_eq!((status.state, status.closed), (State::OtherComputer, false));
}
