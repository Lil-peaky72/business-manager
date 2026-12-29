use gemini_m3_qa::{
    file_has_plaintext_sqlite_header, integrity_check_ok, open_sqlcipher, run_migrations,
    sha256_hex, wal_checkpoint_truncate, MigrationSpec, QaDbError,
};
use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};
use tempfile::TempDir;

const KEY_A: &str = "qa-only-key-alpha-987654321";
const KEY_B: &str = "qa-only-key-bravo-123456789";

fn migrations() -> Vec<MigrationSpec> {
    vec![MigrationSpec {
        version: 1,
        name: "suppliers_and_orders",
        sql: "CREATE TABLE suppliers (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
              CREATE TABLE purchase_orders (
                id INTEGER PRIMARY KEY,
                supplier_id INTEGER NOT NULL REFERENCES suppliers(id)
              );",
        expected_sha256: None,
    }]
}

#[test]
fn encrypted_database_reopens_and_rejects_plaintext_header() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("qa.db");
    let mut db = open_sqlcipher(&path, Some(KEY_A), true).unwrap();
    run_migrations(&mut db, &migrations(), 1).unwrap();
    db.execute("INSERT INTO suppliers(name) VALUES ('Example supplier')", []).unwrap();
    wal_checkpoint_truncate(&db).unwrap();
    drop(db);

    assert!(!file_has_plaintext_sqlite_header(&path).unwrap());
    let reopened = open_sqlcipher(&path, Some(KEY_A), false).unwrap();
    let count: i64 = reopened.query_row("SELECT count(*) FROM suppliers", [], |row| row.get(0)).unwrap();
    assert_eq!(count, 1);
    assert!(integrity_check_ok(&reopened).unwrap());
}

#[test]
fn missing_and_wrong_keys_are_rejected() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("keys.db");
    let db = open_sqlcipher(&path, Some(KEY_A), true).unwrap();
    db.execute_batch("CREATE TABLE sample (id INTEGER PRIMARY KEY)").unwrap();
    drop(db);

    assert!(matches!(open_sqlcipher(&path, None, false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&path, Some(" "), false), Err(QaDbError::MissingKey)));
    assert!(matches!(open_sqlcipher(&path, Some(KEY_B), false), Err(QaDbError::InvalidKeyOrCorrupt)));
}

#[test]
fn missing_database_is_not_created_when_create_is_false() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("missing.db");
    assert!(matches!(open_sqlcipher(&path, Some(KEY_A), false), Err(QaDbError::MissingDatabase(_))));
    assert!(!path.exists());
}

#[test]
fn foreign_keys_and_transaction_rollback_are_enforced() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("constraints.db");
    let mut db = open_sqlcipher(&path, Some(KEY_A), true).unwrap();
    run_migrations(&mut db, &migrations(), 1).unwrap();

    assert!(db.execute("INSERT INTO purchase_orders(supplier_id) VALUES (999)", []).is_err());
    let tx = db.transaction().unwrap();
    tx.execute("INSERT INTO suppliers(name) VALUES ('Must roll back')", []).unwrap();
    tx.rollback().unwrap();

    let count: i64 = db.query_row("SELECT count(*) FROM suppliers", [], |row| row.get(0)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migrations_are_idempotent_and_check_checksums_and_schema_versions() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("migrations.db");
    let mut db = open_sqlcipher(&path, Some(KEY_A), true).unwrap();
    let specs = migrations();
    run_migrations(&mut db, &specs, 1).unwrap();
    run_migrations(&mut db, &specs, 1).unwrap();

    let wrong_hash = sha256_hex("DROP TABLE suppliers;");
    let wrong_hash: &'static str = Box::leak(wrong_hash.into_boxed_str());
    let altered = [MigrationSpec {
        version: 1,
        name: "suppliers_and_orders",
        sql: specs[0].sql,
        expected_sha256: Some(wrong_hash),
    }];
    assert!(matches!(run_migrations(&mut db, &altered, 1), Err(QaDbError::ChecksumMismatch { version: 1 })));

    db.execute(
        "INSERT INTO _qa_schema_migrations(version, name, checksum) VALUES (99, 'future', 'x')",
        [],
    ).unwrap();
    assert!(matches!(
        run_migrations(&mut db, &specs, 1),
        Err(QaDbError::UnsupportedSchema { found: 99, supported: 1 })
    ));
}

#[test]
fn modified_ciphertext_is_rejected_on_reopen() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("tampered.db");
    let db = open_sqlcipher(&path, Some(KEY_A), true).unwrap();
    db.execute_batch("CREATE TABLE payload (id INTEGER PRIMARY KEY, value TEXT)").unwrap();
    wal_checkpoint_truncate(&db).unwrap();
    drop(db);

    let mut file = OpenOptions::new().write(true).open(&path).unwrap();
    file.seek(SeekFrom::Start(128)).unwrap();
    file.write_all(b"tampered-ciphertext").unwrap();
    file.sync_all().unwrap();
    drop(file);

    assert!(matches!(
        open_sqlcipher(&path, Some(KEY_A), false),
        Err(QaDbError::InvalidKeyOrCorrupt)
    ));
}
