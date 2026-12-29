use gemini_recovery_qa::{
    create_backup_snapshot, open_sqlcipher, restore_backup_snapshot, run_migrations, MigrationSpec,
    RecoveryKeyProvider, RecoveryQaError, StaticKeyProvider, UnavailableKeyProvider,
};
use std::fs::{self, OpenOptions};
use std::io::{Seek, Write};
use tempfile::TempDir;

const KEY: &str = "qa-synthetic-backup-key-002";

#[test]
fn create_and_restore_backup_snapshot() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let backup = dir.path().join("primary.bak");
    let restored = dir.path().join("restored.db");

    let conn = open_sqlcipher(&src, Some(KEY), true).unwrap();
    run_migrations(
        &conn,
        &[MigrationSpec {
            version: 1,
            name: "init",
            sql: "CREATE TABLE ledger (id INTEGER PRIMARY KEY, amount INTEGER NOT NULL);",
            expected_sha256: None,
        }],
    )
    .unwrap();
    conn.execute("INSERT INTO ledger (amount) VALUES (250000);", [])
        .unwrap();
    drop(conn);

    let digest = create_backup_snapshot(&src, KEY, &backup, false).unwrap();
    restore_backup_snapshot(&backup, Some(&digest), &restored, KEY, false).unwrap();

    let check = open_sqlcipher(&restored, Some(KEY), false).unwrap();
    let sum: i64 = check
        .query_row("SELECT COALESCE(SUM(amount), 0) FROM ledger;", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(sum, 250000);
}

#[test]
fn rejects_corrupted_incomplete_and_interrupted_backups() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let interrupted = dir.path().join("interrupted.bak");
    let good_bak = dir.path().join("good.bak");
    let target = dir.path().join("target.db");

    let conn = open_sqlcipher(&src, Some(KEY), true).unwrap();
    conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(conn);

    let err = create_backup_snapshot(&src, KEY, &interrupted, true).unwrap_err();
    assert!(matches!(err, RecoveryQaError::IncompleteBackup));
    assert!(matches!(
        restore_backup_snapshot(&interrupted, None, &target, KEY, false),
        Err(RecoveryQaError::MissingBackup(_))
    ));

    let digest = create_backup_snapshot(&src, KEY, &good_bak, false).unwrap();
    let mut f = OpenOptions::new().write(true).open(&good_bak).unwrap();
    f.seek(std::io::SeekFrom::Start(64)).unwrap();
    f.write_all(b"BAD_BYTES").unwrap();
    drop(f);

    assert!(matches!(
        restore_backup_snapshot(&good_bak, Some(&digest), &target, KEY, false),
        Err(RecoveryQaError::CorruptBackup)
    ));
}

#[test]
fn prevents_accidental_overwrite_and_detects_key_errors() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("primary.db");
    let bak = dir.path().join("good.bak");
    let existing_target = dir.path().join("existing.db");

    let c1 = open_sqlcipher(&src, Some(KEY), true).unwrap();
    c1.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(c1);

    let c2 = open_sqlcipher(&existing_target, Some(KEY), true).unwrap();
    c2.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(c2);

    let digest = create_backup_snapshot(&src, KEY, &bak, false).unwrap();
    let block = restore_backup_snapshot(&bak, Some(&digest), &existing_target, KEY, false);
    assert!(matches!(block, Err(RecoveryQaError::SilentRecreateBlocked)));

    assert!(matches!(
        StaticKeyProvider(None).resolve_key(),
        Err(RecoveryQaError::MissingKey)
    ));
    assert!(matches!(
        UnavailableKeyProvider.resolve_key(),
        Err(RecoveryQaError::KeyProviderUnavailable)
    ));
    let _ = fs::remove_file(bak);
}

#[test]
fn a_bad_backup_never_replaces_the_existing_database() {
    let dir = TempDir::new().unwrap();
    let live = dir.path().join("live.db");
    let bad = dir.path().join("bad.bak");

    let conn = open_sqlcipher(&live, Some(KEY), true).unwrap();
    conn.execute_batch("CREATE TABLE t (v INTEGER); INSERT INTO t VALUES (42);")
        .unwrap();
    drop(conn);
    let before = fs::read(&live).unwrap();

    // Correct digest, unreadable content.
    fs::write(&bad, vec![7u8; 8192]).unwrap();
    let digest = gemini_recovery_qa::sha256_bytes(&fs::read(&bad).unwrap());
    assert!(restore_backup_snapshot(&bad, Some(&digest), &live, KEY, true).is_err());
    // No digest at all.
    assert!(matches!(
        restore_backup_snapshot(&bad, None, &live, KEY, true),
        Err(RecoveryQaError::CorruptBackup)
    ));
    assert_eq!(fs::read(&live).unwrap(), before);
}

#[test]
fn restore_replaces_an_existing_database_when_allowed() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src.db");
    let live = dir.path().join("live.db");
    let bak = dir.path().join("src.bak");
    for (path, value) in [(&src, 1), (&live, 2)] {
        let conn = open_sqlcipher(path, Some(KEY), true).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE t (v INTEGER); INSERT INTO t VALUES ({value});"
        ))
        .unwrap();
    }
    create_backup_snapshot(&src, KEY, &bak, false).unwrap();
    assert!(matches!(
        create_backup_snapshot(&src, KEY, &bak, false),
        Err(RecoveryQaError::BackupExists(_))
    ));
    restore_backup_snapshot(&bak, None, &live, KEY, true).unwrap();
    let conn = open_sqlcipher(&live, Some(KEY), false).unwrap();
    let value: i64 = conn
        .query_row("SELECT v FROM t;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(value, 1);
}
