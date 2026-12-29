pub mod actor;
pub mod database;
pub mod startup;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use crate::database::*;
    use crate::startup::*;

    struct Fake {
        init: fn() -> Result<(), DatabaseError>,
        verify: fn() -> Result<DatabaseInfo, DatabaseError>,
    }
    impl LocalDatabase for Fake {
        fn initialize(&self, c: &DatabaseContext) -> Result<(), DatabaseError> {
            assert!(c.data_dir.is_dir());
            (self.init)()
        }
        fn verify(&self) -> Result<DatabaseInfo, DatabaseError> {
            (self.verify)()
        }
    }

    fn dir() -> Result<PathBuf, String> {
        Ok(std::env::temp_dir().join(format!("bm-core-test-{}", std::process::id())))
    }
    fn err(code: DatabaseErrorCode) -> DatabaseError {
        DatabaseError {
            code,
            detail: "private detail".into(),
        }
    }
    const OK: fn() -> Result<DatabaseInfo, DatabaseError> =
        || Ok(DatabaseInfo { schema_version: 7 });

    #[test]
    fn starts_when_database_is_ready() {
        let db = Fake {
            init: || Ok(()),
            verify: OK,
        };
        let report = run_startup(&db, dir(), "1.2.3", &|_| {});
        assert!(matches!(
            report,
            StartupReport::Started {
                database: DatabaseState { schema_version: 7 },
                ..
            }
        ));
    }

    #[test]
    fn initialization_and_verification_failures_name_their_step_and_log_detail() {
        let logged = RefCell::new(String::new());
        let log = |line: &str| logged.borrow_mut().push_str(line);
        let db = Fake {
            init: || Err(err(DatabaseErrorCode::Locked)),
            verify: OK,
        };
        assert!(matches!(
            run_startup(&db, dir(), "1", &log),
            StartupReport::Failed {
                step: Step::DatabaseInitialize,
                code: DatabaseErrorCode::Locked
            }
        ));
        assert!(logged.borrow().contains("private detail"));

        let db = Fake {
            init: || Ok(()),
            verify: || Err(err(DatabaseErrorCode::IntegrityFailed)),
        };
        assert!(matches!(
            run_startup(&db, dir(), "1", &log),
            StartupReport::Failed {
                step: Step::DatabaseVerify,
                code: DatabaseErrorCode::IntegrityFailed
            }
        ));
    }

    #[test]
    fn a_panic_in_the_database_becomes_a_failure() {
        let db = Fake {
            init: || panic!("boom"),
            verify: OK,
        };
        assert!(matches!(
            run_startup(&db, dir(), "1", &|_| {}),
            StartupReport::Failed {
                step: Step::DatabaseInitialize,
                ..
            }
        ));
    }

    #[test]
    fn an_unusable_data_directory_fails_at_the_environment_step() {
        let report = run_startup(
            &Fake {
                init: || Ok(()),
                verify: OK,
            },
            Err("no profile".into()),
            "1",
            &|_| {},
        );
        assert!(matches!(
            report,
            StartupReport::Failed {
                step: Step::Environment,
                ..
            }
        ));
    }
}
