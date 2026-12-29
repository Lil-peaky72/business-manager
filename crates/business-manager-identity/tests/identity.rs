//! End to end against the real encrypted database, on real files.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bm_core::actor::{ActorError, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::*;

const KEY: [u8; 32] = [0x42; 32];
const PASSWORD: &str = "correct horse battery";

#[derive(Clone)]
struct TestClock(Arc<Mutex<(Instant, SystemTime)>>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new((Instant::now(), SystemTime::now()))))
    }
    fn advance(&self, seconds: u64) {
        let mut now = self.0.lock().unwrap();
        now.0 += Duration::from_secs(seconds);
        now.1 += Duration::from_secs(seconds);
    }
}

impl Clock for TestClock {
    fn wall(&self) -> SystemTime {
        self.0.lock().unwrap().1
    }
    fn monotonic(&self) -> Instant {
        self.0.lock().unwrap().0
    }
}

type Service = Identity<Mutex<Database>, TestClock>;

fn open(path: &Path, clock: &TestClock) -> Service {
    let database = Mutex::new(Database::open(path, &KEY).unwrap());
    Identity::with_clock(database, clock.clone()).unwrap()
}

fn registration() -> Registration {
    Registration {
        business_name: "Test Traders".into(),
        owner_name: "Test Owner".into(),
        login: "Owner".into(),
        password: PASSWORD.to_owned().into(),
    }
}

fn setup() -> (tempfile::TempDir, TestClock, Service) {
    let dir = tempfile::tempdir().unwrap();
    let clock = TestClock::new();
    let service = open(&dir.path().join("business.db"), &clock);
    (dir, clock, service)
}

fn registered() -> (tempfile::TempDir, TestClock, Service) {
    let (dir, clock, service) = setup();
    service.register(registration()).unwrap();
    (dir, clock, service)
}

fn sign_in(service: &Service) -> Result<SessionInfo, IdentityError> {
    service.login("owner", PASSWORD.to_owned().into())
}

fn sql(dir: &tempfile::TempDir, statement: &str) -> Result<(), rusqlite::Error> {
    let mut other = Database::open(dir.path().join("business.db"), &KEY).unwrap();
    other.transaction(|tx| tx.execute_batch(statement))
}

#[test]
fn clean_install_registers_signs_in_and_out() {
    let (_dir, _clock, service) = setup();
    assert!(!service.is_registered().unwrap());
    assert_eq!(sign_in(&service).unwrap_err(), IdentityError::NotRegistered);
    service.register(registration()).unwrap();
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));

    assert!(sign_in(&service).unwrap().is_owner);
    let actor = service.require_actor().unwrap();
    assert!(actor.is_owner);
    assert_eq!(service.profile().unwrap().currency, "TZS");

    service.logout();
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));
    assert_eq!(
        service.profile().unwrap_err(),
        IdentityError::NotAuthenticated
    );
}

#[test]
fn passwords_are_stored_only_as_salted_argon2id() {
    let (dir, _clock, _service) = registered();
    let db = Database::open(dir.path().join("business.db"), &KEY).unwrap();
    let hash: String = db
        .read(|c| c.query_row("SELECT password_hash FROM app_user", [], |r| r.get(0)))
        .unwrap();
    assert!(
        hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{hash}"
    );
    assert!(!hash.contains(PASSWORD));
    assert_ne!(
        password::hash(PASSWORD).unwrap(),
        password::hash(PASSWORD).unwrap()
    );
}

#[test]
fn a_second_owner_cannot_be_bootstrapped() {
    let (dir, clock, service) = registered();
    assert_eq!(
        service.register(registration()),
        Err(IdentityError::AlreadyRegistered)
    );
    drop(service);
    let reopened = open(&dir.path().join("business.db"), &clock);
    assert_eq!(
        reopened.register(registration()),
        Err(IdentityError::AlreadyRegistered)
    );
    // The database itself refuses a second bootstrap record, or removal of the first.
    assert!(
        sql(
            &dir,
            "INSERT INTO owner_bootstrap SELECT 2, business_id, user_id FROM owner_bootstrap"
        )
        .is_err()
    );
    assert!(sql(&dir, "DELETE FROM owner_bootstrap").is_err());
}

#[test]
fn concurrent_bootstrap_has_one_winner() {
    let (_dir, _clock, service) = setup();
    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| service.register(registration())))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
}

#[test]
fn invalid_input_is_rejected_and_nothing_is_written() {
    let (_dir, _clock, service) = setup();
    for (field, value) in [
        ("businessName", "   "),
        ("ownerName", "a\nb"),
        ("login", "a b"),
        ("login", "ab"),
        ("password", "short"),
    ] {
        let mut input = registration();
        match field {
            "businessName" => input.business_name = value.into(),
            "ownerName" => input.owner_name = value.into(),
            "login" => input.login = value.into(),
            _ => input.password = value.to_owned().into(),
        }
        assert_eq!(service.register(input), Err(IdentityError::Invalid(field)));
    }
    assert!(!service.is_registered().unwrap());
}

#[test]
fn wrong_password_and_unknown_login_look_the_same_and_are_not_injectable() {
    let (_dir, _clock, service) = registered();
    for login in ["owner", "nobody", "' OR 1=1 --"] {
        assert_eq!(
            service
                .login(login, "wrong password!!".to_owned().into())
                .unwrap_err(),
            IdentityError::InvalidCredentials
        );
    }
}

#[test]
fn repeated_failures_lock_and_the_lock_survives_a_restart() {
    let (dir, clock, service) = registered();
    let wrong = || "wrong password!!".to_owned().into();
    for _ in 0..FREE_ATTEMPTS {
        assert_eq!(
            service.login("owner", wrong()).unwrap_err(),
            IdentityError::InvalidCredentials
        );
    }
    let locked = IdentityError::LockedOut {
        retry_after_seconds: BASE_LOCK_SECONDS,
    };
    assert_eq!(sign_in(&service).unwrap_err(), locked);
    drop(service);
    let service = open(&dir.path().join("business.db"), &clock);
    assert_eq!(sign_in(&service).unwrap_err(), locked);
    clock.advance(BASE_LOCK_SECONDS as u64);
    sign_in(&service).unwrap();
}

#[test]
fn sessions_expire_when_idle_and_at_the_absolute_limit() {
    let (_dir, clock, service) = registered();
    sign_in(&service).unwrap();
    clock.advance(IDLE_TIMEOUT.as_secs() - 1);
    service.require_actor().unwrap();
    clock.advance(IDLE_TIMEOUT.as_secs());
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));

    sign_in(&service).unwrap();
    let steps = ABSOLUTE_TIMEOUT.as_secs() / 600;
    for _ in 1..steps {
        clock.advance(600);
        service.require_actor().unwrap();
    }
    clock.advance(600);
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));
}

#[test]
fn sessions_do_not_survive_a_restart() {
    let (dir, clock, service) = registered();
    sign_in(&service).unwrap();
    drop(service);
    let service = open(&dir.path().join("business.db"), &clock);
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));
}

#[test]
fn account_changes_end_the_session_and_reactivation_does_not_revive_it() {
    // The owner of an active business cannot be disabled, so suspend it first.
    let (dir, _clock, service) = registered();
    sign_in(&service).unwrap();
    assert!(sql(&dir, "UPDATE app_user SET status='disabled'").is_err());
    sql(
        &dir,
        "UPDATE business SET status='suspended'; UPDATE app_user SET status='disabled';
         UPDATE app_user SET status='active'; UPDATE business SET status='active';",
    )
    .unwrap();
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));

    sign_in(&service).unwrap();
    sql(
        &dir,
        "UPDATE app_user SET password_hash = password_hash || ''",
    )
    .unwrap();
    service.require_actor().unwrap();
    sql(&dir, "UPDATE app_user SET password_hash = 'changed'").unwrap();
    assert_eq!(service.require_actor(), Err(ActorError::NotAuthenticated));
}

#[test]
fn profile_updates_are_validated_and_persist() {
    let (dir, clock, service) = registered();
    let update = |name: &str, zone: &str| ProfileUpdate {
        name: name.into(),
        time_zone: zone.into(),
        locale: "sw-TZ".into(),
    };
    assert_eq!(
        service
            .update_profile(update("X", "Africa/Dar_es_Salaam"))
            .unwrap_err(),
        IdentityError::NotAuthenticated
    );
    sign_in(&service).unwrap();
    assert_eq!(
        service
            .update_profile(update("X", "no spaces"))
            .unwrap_err(),
        IdentityError::Invalid("timeZone")
    );
    service
        .update_profile(update("Renamed", "Africa/Nairobi"))
        .unwrap();
    drop(service);
    let service = open(&dir.path().join("business.db"), &clock);
    sign_in(&service).unwrap();
    assert_eq!(service.profile().unwrap().name, "Renamed");
}
