use gemini_recovery_qa::{
    evaluate_startup, open_sqlcipher, MigrationSpec, StartupOutcome, StaticKeyProvider,
    UnavailableKeyProvider,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY: &str = "qa-synthetic-startup-key-003";

#[test]
fn covers_all_startup_failure_and_recovery_states() {
    let dir = TempDir::new().unwrap();
    let missing_db = dir.path().join("missing.db");

    assert_eq!(
        evaluate_startup(
            &missing_db,
            &StaticKeyProvider(Some(KEY.into())),
            &[],
            false
        ),
        StartupOutcome::RecoveryRequired {
            code: "MISSING_DATABASE",
            detail: "Local database file is missing. Restore from backup or run setup.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(&missing_db, &StaticKeyProvider(Some(KEY.into())), &[], true),
        StartupOutcome::RecoveryRequired {
            code: "SILENT_RECREATE_BLOCKED",
            detail: "Database missing; silent empty-database recreation is disallowed.".into(),
        }
    );

    let db = dir.path().join("app.db");
    let conn = open_sqlcipher(&db, Some(KEY), true).unwrap();
    conn.execute_batch("CREATE TABLE meta (k TEXT PRIMARY KEY);")
        .unwrap();
    drop(conn);

    assert_eq!(
        evaluate_startup(&db, &StaticKeyProvider(None), &[], false),
        StartupOutcome::RecoveryRequired {
            code: "MISSING_KEY",
            detail: "Encryption key is missing.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(&db, &UnavailableKeyProvider, &[], false),
        StartupOutcome::RecoveryRequired {
            code: "KEY_PROVIDER_UNAVAILABLE",
            detail: "Encryption key store is inaccessible.".into(),
        }
    );

    assert_eq!(
        evaluate_startup(
            &db,
            &StaticKeyProvider(Some("wrong-key".into())),
            &[],
            false
        ),
        StartupOutcome::RecoveryRequired {
            code: "INVALID_KEY_OR_CORRUPT",
            detail: "Unable to decrypt or verify database header.".into(),
        }
    );

    let bad_migration = vec![MigrationSpec {
        version: 99,
        name: "broken_sql",
        sql: "CREATE TABLE INVALID SYNTAX;",
        expected_sha256: None,
    }];
    let mig_outcome = evaluate_startup(
        &db,
        &StaticKeyProvider(Some(KEY.into())),
        &bad_migration,
        false,
    );
    assert!(matches!(
        mig_outcome,
        StartupOutcome::RecoveryRequired {
            code: "MIGRATION_FAILED",
            ..
        }
    ));

    let len = fs::metadata(&db).unwrap().len();
    let mut f = OpenOptions::new().write(true).open(&db).unwrap();
    f.seek(std::io::SeekFrom::Start(len / 2)).unwrap();
    f.write_all(b"CORRUPT_PAYLOAD").unwrap();
    drop(f);

    let corrupt_outcome = evaluate_startup(&db, &StaticKeyProvider(Some(KEY.into())), &[], false);
    assert!(matches!(
        corrupt_outcome,
        StartupOutcome::RecoveryRequired {
            code: "CORRUPTED_DATABASE",
            ..
        }
    ));
}
