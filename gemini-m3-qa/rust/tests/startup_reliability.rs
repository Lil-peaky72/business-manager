use gemini_m3_qa::{run_startup_sequence, StartupAdapter, StartupStatus};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct MockStartup {
    key_ok: AtomicBool,
    exists: AtomicBool,
    fail_attempts_left: AtomicUsize,
    silent_recreate: bool,
}

impl StartupAdapter for MockStartup {
    fn key_available(&self) -> bool { self.key_ok.load(Ordering::SeqCst) }
    fn db_exists(&self) -> bool { self.exists.load(Ordering::SeqCst) }
    fn open_and_migrate(&self) -> Result<(), String> {
        let left = self.fail_attempts_left.load(Ordering::SeqCst);
        if left > 0 {
            self.fail_attempts_left.store(left - 1, Ordering::SeqCst);
            Err("transient lock".into())
        } else {
            Ok(())
        }
    }
    fn allow_silent_recreate(&self) -> bool { self.silent_recreate }
}

#[test]
fn startup_flows_and_retry_behavior() {
    let first_run = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(false),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: false,
    };
    assert_eq!(run_startup_sequence(&first_run), StartupStatus::NeedsSetup);

    let key_fail = MockStartup {
        key_ok: AtomicBool::new(false),
        exists: AtomicBool::new(true),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: false,
    };
    assert!(matches!(
        run_startup_sequence(&key_fail),
        StartupStatus::Failed { code: "KEY_PROVIDER_UNAVAILABLE", .. }
    ));

    let retry_flow = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(true),
        fail_attempts_left: AtomicUsize::new(1),
        silent_recreate: false,
    };
    assert!(matches!(
        run_startup_sequence(&retry_flow),
        StartupStatus::Failed { code: "DB_INIT_FAILED", .. }
    ));
    assert_eq!(run_startup_sequence(&retry_flow), StartupStatus::Ready);

    let unsafe_recreate = MockStartup {
        key_ok: AtomicBool::new(true),
        exists: AtomicBool::new(false),
        fail_attempts_left: AtomicUsize::new(0),
        silent_recreate: true,
    };
    assert!(matches!(
        run_startup_sequence(&unsafe_recreate),
        StartupStatus::Failed { code: "UNSAFE_RECREATE_BLOCKED", .. }
    ));
}
