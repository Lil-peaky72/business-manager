use gemini_recovery_qa::{
    integrity_check_ok, is_plaintext_sqlite_header, open_sqlcipher, run_migrations, sha256_sql,
    wal_checkpoint_truncate, MigrationSpec, RecoveryQaError,
};
use tempfile::TempDir;

const TEST_KEY_GOOD: &str = "qa-synthetic-key-good-001";
const TEST_KEY_BAD: &str = "qa-synthetic-key-bad-999";

fn base_migrations() -> Vec<MigrationSpec> {
    vec![MigrationSpec {
        version: 1,
        name: "create_parties_and_orders",
        sql: "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
              CREATE TABLE invoices (
                id INTEGER PRIMARY KEY,
                customer_id INTEGER NOT NULL REFERENCES customers(id)
              );",
        expected_sha256: None,
    }]
}

#[test]
fn create_reopen_and_reject_wrong_key() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_auth.db");

    let conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();
    run_migrations(&conn, &base_migrations()).unwrap();
    conn.execute("INSERT INTO customers (name) VALUES ('Ilala Traders');", [])
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    assert!(!is_plaintext_sqlite_header(&db).unwrap());

    let reopened = open_sqlcipher(&db, Some(TEST_KEY_GOOD), false).unwrap();
    assert!(integrity_check_ok(&reopened).unwrap());

    let wrong = open_sqlcipher(&db, Some(TEST_KEY_BAD), false);
    assert!(matches!(wrong, Err(RecoveryQaError::InvalidKeyOrCorrupt)));
}

#[test]
fn rollback_and_foreign_key_constraints() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_tx.db");
    let mut conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();
    run_migrations(&conn, &base_migrations()).unwrap();

    assert!(conn
        .execute("INSERT INTO invoices (customer_id) VALUES (404);", [])
        .is_err());

    let tx = conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO customers (name) VALUES ('Rolled Back Co');",
        [],
    )
    .unwrap();
    tx.rollback().unwrap();

    let count: i64 = conn
        .query_row("SELECT count(*) FROM customers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migration_idempotency_and_checksum_mismatch() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("recovery_mig.db");
    let conn = open_sqlcipher(&db, Some(TEST_KEY_GOOD), true).unwrap();

    let migs = base_migrations();
    run_migrations(&conn, &migs).unwrap();
    run_migrations(&conn, &migs).unwrap();

    let tampered = vec![MigrationSpec {
        version: 1,
        name: "create_parties_and_orders",
        sql: migs[0].sql,
        expected_sha256: Some(Box::leak(sha256_sql("SELECT 1;").into_boxed_str())),
    }];

    let err = run_migrations(&conn, &tampered).unwrap_err();
    assert!(matches!(
        err,
        RecoveryQaError::ChecksumMismatch { version: 1, .. }
    ));
}
