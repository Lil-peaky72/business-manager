//! From the customer's request, through the developer's approval, and back into
//! the customer's program: by hand and by itself.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::{Identity, Registration};
use business_manager_licensing::installed::{self, activation_request, licence_status};
use business_manager_licensing::{self as licensing, State, TrustedKeys, usage};
use business_manager_operations::{OpsError, locations, reports};
use business_manager_vendor::{
    Contact, CustomerView, Decision, Place, SettingsInput, Terms, Vault, VendorError, publish,
};
use ed25519_dalek::SigningKey;

const KEY: [u8; 32] = [0x44; 32];
const PASSWORD: &str = "correct horse battery";
const EMAIL: &str = "developer@example.com";

struct Shop {
    _dir: tempfile::TempDir,
    db: Database,
    owner: Actor,
    device: SigningKey,
}

impl Shop {
    fn new(seed: u8) -> Self {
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
        Self {
            db: Database::open(&path, &KEY).unwrap(),
            _dir: dir,
            owner,
            device: SigningKey::from_bytes(&[seed; 32]),
        }
    }
    fn request(&self) -> String {
        activation_request(&self.db, &self.owner, &self.device, "0.1.0").unwrap()
    }
    fn status(&self, trusted: &TrustedKeys) -> installed::LicenceStatus {
        licence_status(&self.db, &self.owner, trusted, &self.device).unwrap()
    }
    fn paste(
        &mut self,
        trusted: &TrustedKeys,
        text: &str,
    ) -> Result<installed::LicenceStatus, OpsError> {
        installed::import_licence(&mut self.db, &self.owner, trusted, &self.device, text)
    }
    fn day(&self, offset: i64) -> String {
        self.db
            .read(|c| c.query_row("SELECT date('now',?1||' days')", [offset], |r| r.get(0)))
            .unwrap()
    }
    /// Pretends that this computer has already seen a later day.
    fn seen(&self) -> String {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT value FROM app_meta WHERE key='licence.latest_seen'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap()
    }
    fn see(&mut self, day: &str) {
        self.db
            .transaction(|tx| {
                tx.execute(
                    "UPDATE app_meta SET value=?1 WHERE key='licence.latest_seen'",
                    [day],
                )
            })
            .unwrap();
    }
}

struct Desk {
    dir: tempfile::TempDir,
    vault: Vault,
    code: String,
}

fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let (vault, code) = Vault::create(&dir.path().join("a.bmvault"), EMAIL, PASSWORD).unwrap();
    Desk {
        dir,
        vault,
        code: code.to_string(),
    }
}

fn terms(starts: &str, ends: Option<&str>) -> Terms {
    Terms {
        edition: "Standard".into(),
        starts_on: starts.into(),
        ends_on: ends.map(str::to_owned),
        grace_days: 0,
        branches: Some(1),
        computers: Some(1),
        users: None,
        online_every_days: None,
        message: String::new(),
    }
}

fn settings(place: &str, target: &str, address: &str, token: Option<&str>) -> SettingsInput {
    SettingsInput {
        contact: EMAIL.into(),
        phone: "+255 658 103 799".into(),
        trial_days: Some(14),
        place: place.into(),
        target: target.into(),
        branch: "main".into(),
        address: address.into(),
        token: token.map(str::to_owned),
    }
}

#[test]
fn a_licence_goes_from_request_to_withdrawal_without_touching_the_records() {
    let mut d = desk();
    let mut s = Shop::new(1);
    let trusted = d.vault.trusted().unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let now = s.status(&trusted);
    assert_eq!(
        (now.state, now.trial, now.days_left, now.contact.as_deref()),
        (State::None, true, Some(14), Some(EMAIL))
    );

    let request = s.request();
    let seen = d.vault.read_request(&request).unwrap();
    assert_eq!(
        (
            seen.business_name.as_str(),
            seen.customer_id,
            seen.known_computer
        ),
        ("Shop 1", None, false)
    );
    let paid = Contact {
        phone: "+255 700 000 000".into(),
        email: String::new(),
        note: "Paid by M-Pesa".into(),
    };
    let customer = d
        .vault
        .approve(&request, &terms("2026-01-01", Some("2099-12-31")), &paid)
        .unwrap();
    assert_eq!((customer.state, customer.computers.len()), ("active", 1));
    assert!(
        d.vault
            .approve(&request, &terms("2026-01-01", None), &paid)
            .is_err(),
        "one licence for a business"
    );
    let first = d.vault.licence_text(&customer.id).unwrap();
    // What the developer noted about the customer stays with the developer.
    let content =
        String::from_utf8(hex::decode(first.split('.').nth(1).unwrap()).unwrap()).unwrap();
    assert!(!content.contains("M-Pesa") && !content.contains("+255"));

    let now = s.paste(&trusted, &first).unwrap();
    assert_eq!(
        (now.state, now.trial, now.closed),
        (State::Valid, false, false)
    );
    assert!(matches!(
        s.paste(&trusted, &first),
        Err(OpsError::Conflict(_))
    ));

    // Another business, another developer's program, or a copied database cannot use it.
    let mut other = Shop::new(2);
    assert!(matches!(
        other.paste(&trusted, &first),
        Err(OpsError::Invalid { .. })
    ));
    assert!(s.paste(&desk().vault.trusted().unwrap(), &first).is_err());
    assert!(other.paste(&TrustedKeys::default(), &first).is_err());
    let copied = SigningKey::from_bytes(&[9; 32]);
    let elsewhere = licence_status(&s.db, &s.owner, &trusted, &copied).unwrap();
    // A replaced computer keeps working until it is added.
    assert_eq!(
        (elsewhere.state, elsewhere.closed),
        (State::OtherComputer, false)
    );

    // Passing a limit is shown, and stops nothing.
    locations::create_branch(&mut s.db, &s.owner, "TWO", "Second").unwrap();
    assert_eq!(s.status(&trusted).over_limit, ["branches"]);
    let more = Terms {
        branches: Some(3),
        ..terms("2026-01-01", Some("2099-12-31"))
    };
    d.vault.renew(&customer.id, &more, "").unwrap();
    s.paste(&trusted, &d.vault.licence_text(&customer.id).unwrap())
        .unwrap();
    assert!(s.status(&trusted).over_limit.is_empty());

    // A second computer does not fit until the limit is raised.
    let second = SigningKey::from_bytes(&[5; 32]);
    let text = activation_request(&s.db, &s.owner, &second, "0.1.0").unwrap();
    let mut wanted = licensing::read_request(&text).unwrap();
    wanted.device_id = "second".into();
    let text = licensing::write_request(&wanted, &second);
    let seen = d.vault.read_request(&text).unwrap();
    assert_eq!(
        (seen.customer_id, seen.known_computer),
        (Some(customer.id.clone()), false)
    );
    assert!(matches!(
        d.vault.add_computer(&customer.id, &text),
        Err(VendorError::Invalid {
            field: "computers",
            ..
        })
    ));
    let more = Terms {
        computers: Some(2),
        ..more
    };
    d.vault.renew(&customer.id, &more, "").unwrap();
    let both = d.vault.add_computer(&customer.id, &text).unwrap();
    assert_eq!(both.computers.len(), 2);
    d.vault
        .remove_computer(&customer.id, "second", "Sold")
        .unwrap();
    assert!(
        d.vault
            .remove_computer(&customer.id, &seen_device(&both), "x")
            .is_err()
    );

    // Pausing closes the program with a word of explanation; resuming opens it.
    let renewed = d.vault.licence_text(&customer.id).unwrap();
    assert!(
        d.vault
            .decide(&customer.id, Decision::Pause, " ", "")
            .is_err(),
        "a reason is needed"
    );
    d.vault
        .decide(
            &customer.id,
            Decision::Pause,
            "Cheque bounced",
            "Please call me about the payment.",
        )
        .unwrap();
    let now = s
        .paste(&trusted, &d.vault.licence_text(&customer.id).unwrap())
        .unwrap();
    assert_eq!((now.state, now.closed), (State::Suspended, true));
    assert_eq!(
        now.message.as_deref(),
        Some("Please call me about the payment.")
    );
    // An earlier text does not undo it.
    assert!(s.paste(&trusted, &renewed).is_err());
    d.vault
        .decide(&customer.id, Decision::Resume, "", "")
        .unwrap();
    let now = s
        .paste(&trusted, &d.vault.licence_text(&customer.id).unwrap())
        .unwrap();
    assert_eq!((now.state, now.message), (State::Valid, None));

    let gone = d
        .vault
        .decide(&customer.id, Decision::Withdraw, "Contract ended", "")
        .unwrap();
    assert_eq!((gone.state, gone.history.len()), ("withdrawn", 8));
    assert_eq!(
        (
            gone.history[0].action.as_str(),
            gone.history[0].reason.as_str()
        ),
        ("Withdrawn", "Contract ended")
    );
    assert!(d.vault.renew(&customer.id, &more, "").is_err());
    s.paste(&trusted, &d.vault.licence_text(&customer.id).unwrap())
        .unwrap();
    assert!(installed::is_closed(&s.db, &trusted).unwrap());
    // Nothing was lost, and everything can still be taken out.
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
    // The same business can be approved again later.
    let again = d
        .vault
        .approve(&request, &more, &Contact::default())
        .unwrap();
    s.paste(&trusted, &d.vault.licence_text(&again.id).unwrap())
        .unwrap();
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());
}

fn seen_device(customer: &CustomerView) -> String {
    customer.computers[0].device_id.clone()
}

#[test]
fn a_clock_set_back_is_noticed_and_gains_nothing() {
    let mut d = desk();
    let mut s = Shop::new(3);
    let trusted = d.vault.trusted().unwrap();
    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2020-01-01", Some("2098-06-30")),
            &Contact::default(),
        )
        .unwrap()
        .id;
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let now = s.status(&trusted);
    assert_eq!((now.state, now.clock_set_back), (State::Valid, false));
    // This computer once saw a day after the licence ended.
    s.see("2098-07-01");
    installed::note_today(&mut s.db, &trusted).unwrap();
    let now = s.status(&trusted);
    assert_eq!((now.state, now.clock_set_back), (State::Expired, true));
}

#[test]
fn a_clock_that_stands_still_does_not_make_a_licence_last_for_ever() {
    let mut d = desk();
    let mut s = Shop::new(5);
    let trusted = d.vault.trusted().unwrap();
    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2020-01-01", Some("2098-06-30")),
            &Contact::default(),
        )
        .unwrap()
        .id;
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    let hours = |n: u64| Duration::from_secs(n * 60 * 60);
    installed::note_today(&mut s.db, &trusted).unwrap();
    // From here on this computer's clock never passes the last paid day.
    s.see("2098-06-30");
    for _ in 0..3 {
        installed::note_use(&mut s.db, &trusted, hours(8)).unwrap();
    }
    // A program can be open for a whole day on one date.
    assert_eq!(s.status(&trusted).state, State::Valid);
    installed::note_use(&mut s.db, &trusted, hours(1)).unwrap();
    assert_eq!(s.status(&trusted).state, State::Expired);
    assert!(installed::is_closed(&s.db, &trusted).unwrap());
}

#[test]
fn a_clock_that_is_right_is_never_hurried() {
    let d = desk();
    let mut s = Shop::new(6);
    let trusted = d.vault.trusted().unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let today = s.seen();
    // Open all of yesterday, and still open today.
    s.see(&licensing::date(licensing::days(&today).unwrap() - 1));
    installed::note_use(&mut s.db, &trusted, Duration::from_secs(1)).unwrap();
    assert_eq!(s.seen(), today);
    installed::note_use(&mut s.db, &trusted, Duration::from_secs(23 * 60 * 60)).unwrap();
    assert_eq!(s.seen(), today);
}

#[test]
fn a_customer_can_be_asked_to_go_online_so_that_a_pause_arrives() {
    let mut d = desk();
    let mut s = Shop::new(7);
    let every = |days| Terms {
        online_every_days: Some(days),
        ..terms("2026-01-01", Some("2099-12-31"))
    };
    // Nobody is asked to fetch what is not there.
    assert!(matches!(
        d.vault.approve(&s.request(), &every(30), &Contact::default()),
        Err(VendorError::Invalid { field, .. }) if field == "onlineEveryDays"
    ));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap().to_owned();
    d.vault
        .save_settings(&settings("folder", &path, "https://example.com/a", None))
        .unwrap();
    let trusted = d.vault.trusted().unwrap();
    let id = d
        .vault
        .approve(&s.request(), &every(30), &Contact::default())
        .unwrap()
        .id;
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let start = licensing::days(&s.seen()).unwrap();
    let day = |n: i64| licensing::date(start + n);
    let told = |s: &Shop| installed::notice(&s.db, &s.owner, &trusted).unwrap();

    // Quiet at first, told during the last week, closed after the last day.
    let now = s.status(&trusted);
    assert_eq!(now.connect_by, Some(day(30)));
    assert_eq!((now.state, told(&s).show), (State::Valid, false));
    s.see(&day(22));
    assert!(!told(&s).show);
    s.see(&day(23));
    let notice = told(&s);
    assert_eq!((notice.show, notice.closed), (true, false));
    assert_eq!(notice.connect_by, Some(day(30)));
    assert_eq!(notice.connect_days_left, Some(7));
    s.see(&day(30));
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());
    s.see(&day(31));
    assert!(matches!(
        installed::closed_by(&s.db, &trusted).unwrap(),
        Some(OpsError::NeedsInternet)
    ));
    let now = s.status(&trusted);
    assert_eq!((now.state, now.closed), (State::NeedsInternet, true));
    assert!(told(&s).needs_internet);

    // The vendor's address answers with the licence that is already here.
    let sealed = |d: &Desk| {
        let (_, parcels) = d.vault.outgoing().unwrap();
        parcels[0].content.clone()
    };
    let same = sealed(&d);
    assert!(!installed::receive(&mut s.db, &trusted, same.as_bytes()).unwrap());
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());
    assert_eq!(s.status(&trusted).connect_by, Some(day(61)));
    // Something else at that address is not an answer.
    s.see(&day(62));
    assert!(installed::receive(&mut s.db, &trusted, b"<html>Welcome to the hotel</html>").is_err());
    assert!(installed::is_closed(&s.db, &trusted).unwrap());

    // Going online is also how a pause arrives, and it is told as a pause.
    d.vault
        .decide(&id, Decision::Pause, "Not paid", "Please call me.")
        .unwrap();
    let paused = sealed(&d);
    assert!(installed::receive(&mut s.db, &trusted, paused.as_bytes()).unwrap());
    assert!(matches!(
        installed::closed_by(&s.db, &trusted).unwrap(),
        Some(OpsError::LicenceEnded)
    ));
    assert_eq!(s.status(&trusted).connect_by, None);

    // The developer cannot take the address away from under this customer.
    assert!(matches!(
        d.vault.save_settings(&settings("nowhere", "", "", None)),
        Err(VendorError::Invalid { field, .. }) if field == "place"
    ));
    d.vault
        .renew(&id, &terms("2026-01-01", Some("2099-12-31")), "")
        .unwrap();
    d.vault
        .save_settings(&settings("nowhere", "", "", None))
        .unwrap();
}

#[test]
fn the_vendor_is_told_of_a_business_and_never_of_its_records() {
    let mut d = desk();
    let mut s = Shop::new(8);
    let trusted = d.vault.trusted().unwrap();
    let due = |s: &Shop| usage::due(&s.db, &trusted, &s.device, "0.3.0").unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let start = licensing::days(&s.seen()).unwrap();
    let day = |n: i64| licensing::date(start + n);

    // A new business, with all that is needed to approve it.
    let first = due(&s).unwrap();
    assert_eq!(first.kind, usage::Kind::Started);
    assert_eq!(first.title, "Started: Shop 8");
    let request = first.text.lines().last().unwrap();
    let computer = d.vault.read_request(request).unwrap().device_id[..8].to_owned();
    // The whole text, so that nothing else can slip into it.
    let known = |state: String| format!("{state}\nVersion 0.3.0, computer {computer}.");
    assert_eq!(
        first.text,
        format!(
            "{}\n\nTo approve it, paste this under Approve a request in your Licence Manager:\n{request}",
            known(format!("On trial until {}.", day(14)))
        )
    );
    // More than this would arrive as a file instead of a text.
    assert!(first.text.len() < 2048);
    assert_eq!(
        d.vault.read_request(request).unwrap().device_id,
        d.vault.read_request(&s.request()).unwrap().device_id
    );
    // Until it arrived it stays due; then nothing for a week.
    assert_eq!(due(&s), Some(first));
    usage::arrived(&mut s.db, usage::Kind::Started).unwrap();
    assert_eq!(due(&s), None);
    s.see(&day(6));
    assert_eq!(due(&s), None);
    s.see(&day(7));
    let weekly = due(&s).unwrap();
    assert_eq!(weekly.kind, usage::Kind::InUse);
    assert_eq!(weekly.text, known(format!("On trial until {}.", day(14))));
    usage::arrived(&mut s.db, usage::Kind::InUse).unwrap();

    // The end of the trial is told once, and a closed program is not "in use".
    s.see(&day(15));
    let ended = due(&s).unwrap();
    assert_eq!(ended.kind, usage::Kind::TrialEnded);
    assert!(ended.text.contains("BMR1."));
    usage::arrived(&mut s.db, usage::Kind::TrialEnded).unwrap();
    s.see(&day(40));
    assert_eq!(due(&s), None);

    // Approved: weekly again, now with the licence's last day.
    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2026-01-01", Some("2099-12-31")),
            &Contact::default(),
        )
        .unwrap()
        .id;
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    s.see(&day(60));
    let weekly = due(&s).unwrap();
    assert_eq!(weekly.kind, usage::Kind::InUse);
    assert_eq!(weekly.text, known("Licensed until 2099-12-31.".to_owned()));
}

#[test]
fn customers_see_a_phone_number_that_works() {
    let mut d = desk();
    let saved = d
        .vault
        .save_settings(&settings("nowhere", "", "", None))
        .unwrap();
    assert_eq!(saved.phone, "+255658103799");
    assert_eq!(
        d.vault.trusted().unwrap().phone.as_deref(),
        Some("+255658103799")
    );
    for wrong in ["0658103799", "+255 abc", "+12"] {
        let input = SettingsInput {
            phone: wrong.into(),
            ..settings("nowhere", "", "", None)
        };
        assert!(matches!(
            d.vault.save_settings(&input),
            Err(VendorError::Invalid { field, .. }) if field == "phone"
        ));
    }
}

#[test]
fn the_last_month_is_announced_daily_and_then_only_the_way_out_stays_open() {
    let mut d = desk();
    let mut s = Shop::new(4);
    let trusted = d.vault.trusted().unwrap();
    installed::note_today(&mut s.db, &trusted).unwrap();
    let tell = |s: &Shop| installed::notice(&s.db, &s.owner, &trusted).unwrap();

    // A new business is told about its trial on the first day, works, is warned
    // in the last week, then waits for approval.
    let notice = tell(&s);
    assert_eq!(
        (notice.trial, notice.show, notice.closed, notice.days_left),
        (true, true, false, Some(14))
    );
    s.see(&s.day(1));
    assert!(!tell(&s).show);
    s.see(&s.day(7));
    assert!(tell(&s).show);
    s.see(&s.day(14));
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());
    s.see(&s.day(15));
    assert!(tell(&s).closed && installed::is_closed(&s.db, &trusted).unwrap());

    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2020-01-01", Some(&s.day(55))),
            &Contact::default(),
        )
        .unwrap()
        .id;
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    let notice = tell(&s);
    assert_eq!(
        (notice.closed, notice.show, notice.days_left),
        (false, false, Some(55))
    );

    // Twenty days and ten allowed after them: the last month has begun.
    let near = Terms {
        grace_days: 10,
        ..terms("2020-01-01", Some(&s.day(20)))
    };
    d.vault.renew(&id, &near, "").unwrap();
    let now = s
        .paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    assert_eq!(now.closes_on, Some(s.day(30)));
    let notice = tell(&s);
    assert_eq!(
        (notice.show, notice.closed, notice.days_left),
        (true, false, Some(30))
    );
    installed::notice_seen(&mut s.db, &s.owner).unwrap();
    assert!(!tell(&s).show, "once a day is enough");
    s.see(&s.day(1));
    assert!(tell(&s).show, "and again the next day");

    // The last day is open; the day after is not.
    s.see(&s.day(30));
    assert_eq!(
        (
            tell(&s).days_left,
            installed::is_closed(&s.db, &trusted).unwrap()
        ),
        (Some(0), false)
    );
    s.see(&s.day(31));
    assert!(tell(&s).closed && installed::is_closed(&s.db, &trusted).unwrap());
    // Setting the clock back does not reopen it, a new licence does. The signed
    // date also repairs a clock that once ran years ahead.
    s.see("2090-01-01");
    assert!(installed::is_closed(&s.db, &trusted).unwrap());
    d.vault
        .renew(&id, &terms("2020-01-01", Some(&s.day(400))), "")
        .unwrap();
    s.paste(&trusted, &d.vault.licence_text(&id).unwrap())
        .unwrap();
    assert!(!installed::is_closed(&s.db, &trusted).unwrap());
}

#[test]
fn an_approval_reaches_the_customer_by_itself() {
    let mut d = desk();
    let mut s = Shop::new(6);
    let online = tempfile::tempdir().unwrap();
    let folder = online.path().to_str().unwrap();
    assert!(
        d.vault
            .save_settings(&settings("folder", folder, "http://example.com/x", None))
            .is_err()
    );
    let shown = d
        .vault
        .save_settings(&settings("folder", folder, "https://example.com/x/", None))
        .unwrap();
    assert_eq!(shown.address.as_deref(), Some("https://example.com/x"));
    let trusted = d.vault.trusted().unwrap();
    assert!(s.status(&trusted).can_fetch);

    let deliver = |vault: &mut Vault| {
        let (place, parcels) = vault.outgoing().unwrap();
        let count = parcels.len();
        let (done, problem) = publish::send(&place, &parcels);
        assert!(problem.is_none());
        vault.mark_published(&done).unwrap();
        count
    };
    let name = installed::parcel_name(&s.db).unwrap().unwrap();
    let fetch = |s: &mut Shop| {
        let found = std::fs::read(online.path().join(&name)).unwrap();
        installed::receive(&mut s.db, &trusted, &found).unwrap()
    };

    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2026-01-01", Some("2099-12-31")),
            &Contact::default(),
        )
        .unwrap()
        .id;
    assert!(!d.vault.customer(&id).unwrap().published);
    assert_eq!((deliver(&mut d.vault), deliver(&mut d.vault)), (1, 0));
    assert!(d.vault.customer(&id).unwrap().published);
    // Whoever visits that place learns nothing about the customer.
    let public = std::fs::read_to_string(online.path().join(&name)).unwrap();
    assert!(!public.contains("Shop") && !public.contains("BML1") && !name.contains(&id));

    assert!(fetch(&mut s));
    assert!(!fetch(&mut s), "the same approval changes nothing");
    assert_eq!(s.status(&trusted).state, State::Valid);

    // The developer pauses; the customer's program closes without anyone pasting anything.
    d.vault
        .decide(&id, Decision::Pause, "Not paid", "Call me")
        .unwrap();
    assert_eq!(d.vault.settings().unwrap().waiting, 1);
    deliver(&mut d.vault);
    assert!(fetch(&mut s));
    let now = s.status(&trusted);
    assert_eq!(
        (now.state, now.closed, now.message.as_deref()),
        (State::Suspended, true, Some("Call me"))
    );
    d.vault.decide(&id, Decision::Resume, "", "").unwrap();
    deliver(&mut d.vault);
    assert!(fetch(&mut s) && !installed::is_closed(&s.db, &trusted).unwrap());

    // Rubbish, or a parcel signed by someone else, is refused and changes nothing.
    assert!(installed::receive(&mut s.db, &trusted, b"404: Not Found").is_err());
    let business = licensing::read_request(&s.request()).unwrap().business_id;
    let mut thief = desk();
    let forged = thief
        .vault
        .approve(
            &s.request(),
            &terms("2026-01-01", None),
            &Contact::default(),
        )
        .unwrap()
        .id;
    let forged =
        licensing::parcel::write(&business, &thief.vault.licence_text(&forged).unwrap()).unwrap();
    assert!(installed::receive(&mut s.db, &trusted, forged.as_bytes()).is_err());
    assert_eq!(s.status(&trusted).state, State::Valid);
    let kept: i64 =
        s.db.read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE action='licence.received'",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_eq!(kept, 3);
}

#[test]
fn the_vault_opens_only_for_its_owner_and_survives_a_lost_computer() {
    let mut d = desk();
    let path = d.dir.path().join("a.bmvault");
    let s = Shop::new(7);
    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2026-01-01", None),
            &Contact {
                note: "secret note".into(),
                ..Contact::default()
            },
        )
        .unwrap()
        .id;
    d.vault
        .save_settings(&settings(
            "gitHub",
            "someone/licences",
            "",
            Some("ghp_secret"),
        ))
        .unwrap();
    assert!(
        Vault::create(&path, EMAIL, PASSWORD).is_err(),
        "a signing key is never overwritten"
    );
    let file = std::fs::read_to_string(&path).unwrap();
    for hidden in ["Shop 7", "secret note", "ghp_secret", "seed", &id] {
        assert!(!file.contains(hidden), "{hidden}");
    }
    let shown = d.vault.settings().unwrap();
    assert!(
        shown.has_token
            && !serde_json::to_string(&shown)
                .unwrap()
                .contains("ghp_secret")
    );
    assert_eq!(Vault::owner(&path).unwrap().as_deref(), Some(EMAIL));

    // Capital letters in an email address do not matter; anything else does.
    let public = d.vault.settings().unwrap().build_text;
    let again = Vault::open(&path, " Developer@Example.com ", PASSWORD).unwrap();
    assert_eq!(again.settings().unwrap().build_text, public);
    for (name, password) in [
        (EMAIL, "wrong horse battery"),
        ("else@example.com", PASSWORD),
    ] {
        assert!(matches!(
            Vault::open(&path, name, password),
            Err(VendorError::WrongPassword)
        ));
    }

    // A copy on a USB drive opens on another computer.
    let usb = tempfile::tempdir().unwrap();
    let copy = again.save_copy(usb.path()).unwrap();
    let new_place = d.dir.path().join("new/a.bmvault");
    assert!(Vault::bring_in(&path, &copy, EMAIL, PASSWORD).is_err());
    let moved = Vault::bring_in(&new_place, &copy, EMAIL, PASSWORD).unwrap();
    assert_eq!(moved.customer(&id).unwrap().business_name, "Shop 7");

    // The recovery code sets a new password, and the old one stops working.
    assert!(matches!(
        Vault::recover(&path, "0000-0000", "a new long password"),
        Err(VendorError::WrongCode)
    ));
    let typed = d.code.to_lowercase().replace('-', " ");
    let mut back = Vault::recover(&path, &typed, "a new long password").unwrap();
    assert!(Vault::open(&path, EMAIL, PASSWORD).is_err());
    assert!(back.change_password("wrong", "another password 1").is_err());
    back.change_password("a new long password", "another password 1")
        .unwrap();
    assert!(Vault::open(&path, EMAIL, "another password 1").is_ok());
}

/// Just enough of GitHub's file interface to talk to.
fn hub(files: Arc<Mutex<Vec<(String, serde_json::Value)>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (Vec::new(), 0);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head.push(line.trim().to_owned());
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            if head.is_empty() {
                continue;
            }
            let path = head[0]
                .split(' ')
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap()
                .to_owned();
            let allowed = head
                .iter()
                .any(|l| l.eq_ignore_ascii_case("authorization: bearer good"));
            let mut files = files.lock().unwrap();
            let found = files.iter().position(|(p, _)| *p == path);
            let (status, answer) = if !allowed {
                (401, String::from("{}"))
            } else if head[0].starts_with("GET") {
                match found {
                    Some(at) => (200, format!("{{\"sha\":\"v{at}\"}}")),
                    None => (404, "{}".into()),
                }
            } else {
                let sent: serde_json::Value = serde_json::from_slice(&body).unwrap();
                match (found, sent["sha"].as_str()) {
                    (Some(at), Some(sha)) if sha == format!("v{at}") => {
                        files[at].1 = sent;
                        (200, "{}".into())
                    }
                    (None, None) => {
                        files.push((path, sent));
                        (201, "{}".into())
                    }
                    _ => (409, "{}".into()),
                }
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
        }
    });
    address
}

#[test]
fn github_carries_the_approvals_and_problems_are_explained() {
    let mut d = desk();
    let s = Shop::new(8);
    let id = d
        .vault
        .approve(
            &s.request(),
            &terms("2026-01-01", None),
            &Contact::default(),
        )
        .unwrap()
        .id;
    for bad in ["licences", "a/b/c", "../x", "a b/c"] {
        assert!(
            d.vault
                .save_settings(&settings("gitHub", bad, "", Some("good")))
                .is_err(),
            "{bad}"
        );
    }
    assert!(
        d.vault
            .save_settings(&settings("gitHub", "me/licences", "", None))
            .is_err(),
        "a token is needed"
    );
    let shown = d
        .vault
        .save_settings(&settings(
            "gitHub",
            "https://github.com/me/licences/",
            "",
            Some("good"),
        ))
        .unwrap();
    assert_eq!(
        shown.address.as_deref(),
        Some("https://raw.githubusercontent.com/me/licences/main")
    );

    let files = Arc::new(Mutex::new(Vec::new()));
    let api = hub(files.clone());
    for round in 1..=2 {
        let (place, parcels) = d.vault.outgoing().unwrap();
        let (done, problem) = publish::send_to(&api, &place, &parcels);
        assert!(problem.is_none(), "{problem:?}");
        d.vault.mark_published(&done).unwrap();
        assert!(d.vault.customer(&id).unwrap().published, "round {round}");
        d.vault
            .renew(&id, &terms("2026-01-01", Some("2099-01-01")), "")
            .unwrap();
    }
    let stored = files.lock().unwrap().clone();
    assert_eq!(
        stored.len(),
        1,
        "one file for a customer, replaced each time"
    );
    assert!(stored[0].0.starts_with("/repos/me/licences/contents/"));
    assert_eq!(stored[0].1["message"], "Update");

    let (_, parcels) = d.vault.outgoing().unwrap();
    let bad = Place::GitHub {
        repository: "me/licences".into(),
        branch: "main".into(),
        token: "bad".into(),
    };
    let (done, problem) = publish::send_to(&api, &bad, &parcels);
    assert!(done.is_empty() && problem.unwrap().to_string().contains("expired"));
    let (done, problem) = publish::send_to("http://127.0.0.1:1", &bad, &parcels);
    assert!(done.is_empty() && problem.unwrap().to_string().contains("sent later"));
    assert_eq!(d.vault.settings().unwrap().waiting, 1);
}
