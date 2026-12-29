use gemini_m3_qa::{
    file_starts_with_plaintext_sqlite_header, integrity_check_ok, open_sqlcipher, run_migrations,
    sha256_hex, wal_checkpoint_truncate, MigrationSpec, QaDbError,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY_A: &str = "qa-test-key-alpha-987654321";
const KEY_B: &str = "qa-test-key-bravo-123456789";

fn sample_migrations() -> Vec<MigrationSpec> {
    let v1_sql = "CREATE TABLE suppliers (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                  CREATE TABLE purchase_orders (
                    id INTEGER PRIMARY KEY,
                    supplier_id INTEGER NOT NULL REFERENCES suppliers(id)
                  );";
    vec![MigrationSpec {
        version: 1,
        name: "init_suppliers_po",
        sql: v1_sql,
        expected_sha256: None,
    }]
}

#[test]
fn encrypted_db_creation_reopening_and_no_plaintext_header() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_qa.db");

    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    run_migrations(&conn, &sample_migrations(), 1).unwrap();
    conn.execute("INSERT INTO suppliers (name) VALUES ('Mwanza Wholesale');", [])
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    assert!(!file_starts_with_plaintext_sqlite_header(&db_path).unwrap());

    let reopened = open_sqlcipher(&db_path, Some(KEY_A), false).unwrap();
    let count: i64 = reopened
        .query_row("SELECT count(*) FROM suppliers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert!(integrity_check_ok(&reopened).unwrap());
}

#[test]
fn wrong_key_and_missing_key_are_rejected() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_key_test.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);").unwrap();
    drop(conn);

    assert!(matches!(open_sqlcipher(&db_path, None, false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&db_path, Some(""), false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&db_path, Some(KEY_B), false), Err(QaDbError::InvalidKeyOrCorrupt)));
}

#[test]
fn missing_db_is_rejected_when_create_disabled() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("does_not_exist.db");
    assert!(matches!(
        open_sqlcipher(&missing, Some(KEY_A), false),
        Err(QaDbError::MissingDatabase(_))
    ));
}

#[test]
fn transaction_rollback_and_foreign_keys_enforced() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_tx.db");
    let mut conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    run_migrations(&conn, &sample_migrations(), 1).unwrap();

    assert!(conn
        .execute("INSERT INTO purchase_orders (supplier_id) VALUES (9999);", [])
        .is_err());

    let tx = conn.transaction().unwrap();
    tx.execute("INSERT INTO suppliers (name) VALUES ('Temp Supplier');", [])
        .unwrap();
    tx.rollback().unwrap();

    let count: i64 = conn
        .query_row("SELECT count(*) FROM suppliers;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migrations_idempotent_checksum_mismatch_and_unsupported_schema() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_mig.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();

    let migs = sample_migrations();
    run_migrations(&conn, &migs, 1).unwrap();
    run_migrations(&conn, &migs, 1).unwrap();

    let bad_hash = sha256_hex("DROP TABLE suppliers;");
    let bad_migs = vec![MigrationSpec {
        version: 1,
        name: "init_suppliers_po",
        sql: migs[0].sql,
        expected_sha256: Some(Box::leak(bad_hash.into_boxed_str())),
    }];
    assert!(matches!(
        run_migrations(&conn, &bad_migs, 1),
        Err(QaDbError::ChecksumMismatch { version: 1, .. })
    ));

    conn.execute(
        "INSERT INTO _qa_schema_migrations (version, name, checksum) VALUES (99, 'future', 'abc');",
        [],
    )
    .unwrap();
    assert!(matches!(
        run_migrations(&conn, &migs, 1),
        Err(QaDbError::UnsupportedSchema { found: 99, supported: 1 })
    ));
}

#[test]
fn corruption_is_detected_on_reopen() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("bm_corrupt.db");
    let conn = open_sqlcipher(&db_path, Some(KEY_A), true).unwrap();
    conn.execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY, sku TEXT);")
        .unwrap();
    wal_checkpoint_truncate(&conn).unwrap();
    drop(conn);

    let len = fs::metadata(&db_path).unwrap().len();
    let mut f = OpenOptions::new().write(true).open(&db_path).unwrap();
    f.seek(std::io::SeekFrom::Start(len / 2)).unwrap();
    f.write_all(b"CORRUPTED_BLOCK_DATA").unwrap();
    drop(f);

    if let Ok(c) = open_sqlcipher(&db_path, Some(KEY_A), false) {
        assert!(!integrity_check_ok(&c).unwrap_or(false));
    }
}
