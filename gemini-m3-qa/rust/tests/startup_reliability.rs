use gemini_m3_qa::{run_startup_sequence, StartupAdapter, StartupStatus};
use std::cell::Cell;

struct MockStartup {
    key_ok: bool,
    database_exists: bool,
    first_run: bool,
    failures_left: Cell<usize>,
}

impl StartupAdapter for MockStartup {
    fn key_available(&self) -> bool { self.key_ok }
    fn database_exists(&self) -> bool { self.database_exists }
    fn is_first_run(&self) -> bool { self.first_run }
    fn open_and_migrate(&self) -> Result<(), String> {
        let remaining = self.failures_left.get();
        if remaining > 0 {
            self.failures_left.set(remaining - 1);
            Err("temporary database lock".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn distinguishes_first_run_from_missing_existing_database() {
    let first_run = MockStartup {
        key_ok: true, database_exists: false, first_run: true, failures_left: Cell::new(0),
    };
    assert_eq!(run_startup_sequence(&first_run), StartupStatus::NeedsSetup);

    let missing_existing = MockStartup {
        key_ok: true, database_exists: false, first_run: false, failures_left: Cell::new(0),
    };
    assert_eq!(run_startup_sequence(&missing_existing), StartupStatus::RecoveryRequired);
}

#[test]
fn key_failure_and_database_failure_are_reported_without_recreation() {
    let no_key = MockStartup {
        key_ok: false, database_exists: true, first_run: false, failures_left: Cell::new(0),
    };
    assert_eq!(
        run_startup_sequence(&no_key),
        StartupStatus::Failed { code: "KEY_PROVIDER_UNAVAILABLE" }
    );

    let failed_db = MockStartup {
        key_ok: true, database_exists: true, first_run: false, failures_left: Cell::new(1),
    };
    assert_eq!(
        run_startup_sequence(&failed_db),
        StartupStatus::Failed { code: "DB_INIT_FAILED" }
    );
    assert_eq!(run_startup_sequence(&failed_db), StartupStatus::Ready);
}
