//! The adapter against the real database crate, on real files.
//! The protector is a test double; DPAPI has its own test on Windows.

use std::fs;
use std::sync::Arc;

use bm_core::database::*;
use business_manager_identity::{Identity, IdentityError, Registration};
use business_manager_lib::database::{EncryptedDatabase, DATABASE_FILE, KEY_FILE};
use business_manager_lib::key::KeyProtector;
use zeroize::Zeroizing;

struct XorProtector;
impl KeyProtector for XorProtector {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.iter().map(|b| b ^ 0xA5).collect())
    }
    fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        Ok(Zeroizing::new(protected.iter().map(|b| b ^ 0xA5).collect()))
    }
}

fn adapter() -> EncryptedDatabase {
    EncryptedDatabase::new(Box::new(XorProtector))
}

fn context() -> (tempfile::TempDir, DatabaseContext) {
    let dir = tempfile::tempdir().unwrap();
    let context = DatabaseContext {
        data_dir: dir.path().to_owned(),
    };
    (dir, context)
}

fn open(context: &DatabaseContext) -> Result<DatabaseInfo, DatabaseError> {
    let database = adapter();
    database.initialize(context)?;
    database.verify()
}

#[test]
fn creates_an_encrypted_database_and_reopens_it_with_the_same_key() {
    let (dir, context) = context();
    assert_eq!(open(&context).unwrap().schema_version, 13);
    let key = fs::read(dir.path().join(KEY_FILE)).unwrap();
    let header = fs::read(dir.path().join(DATABASE_FILE)).unwrap();
    assert!(!header.starts_with(b"SQLite format 3"));
    assert_eq!(open(&context).unwrap().schema_version, 13);
    assert_eq!(fs::read(dir.path().join(KEY_FILE)).unwrap(), key);
}

#[test]
fn never_replaces_a_missing_key_for_an_existing_database() {
    let (dir, context) = context();
    open(&context).unwrap();
    fs::remove_file(dir.path().join(KEY_FILE)).unwrap();
    assert_eq!(
        open(&context).unwrap_err().code,
        DatabaseErrorCode::KeyUnavailable
    );
    assert!(!dir.path().join(KEY_FILE).exists());
}

#[test]
fn a_wrong_key_fails_to_open_and_is_left_in_place() {
    let (dir, context) = context();
    open(&context).unwrap();
    fs::write(dir.path().join(KEY_FILE), [0u8; 32]).unwrap();
    assert_eq!(
        open(&context).unwrap_err().code,
        DatabaseErrorCode::OpenFailed
    );
    assert_eq!(fs::read(dir.path().join(KEY_FILE)).unwrap(), [0u8; 32]);
}

#[test]
fn a_damaged_key_file_is_reported_as_key_unavailable() {
    let (dir, context) = context();
    fs::write(dir.path().join(KEY_FILE), b"short").unwrap();
    assert_eq!(
        open(&context).unwrap_err().code,
        DatabaseErrorCode::KeyUnavailable
    );
    assert!(!dir.path().join(DATABASE_FILE).exists());
}

#[test]
fn refuses_to_recreate_a_missing_database_when_the_protected_key_remains() {
    let (dir, context) = context();
    open(&context).unwrap();
    fs::remove_file(dir.path().join(DATABASE_FILE)).unwrap();

    assert_eq!(
        open(&context).unwrap_err().code,
        DatabaseErrorCode::KeyUnavailable
    );
    assert!(dir.path().join(KEY_FILE).exists());
    assert!(!dir.path().join(DATABASE_FILE).exists());
}

#[test]
fn identity_works_through_the_startup_adapter_once_it_is_open() {
    let (_dir, context) = context();
    let database = Arc::new(adapter());
    let identity = Identity::new(database.clone()).unwrap();
    assert_eq!(identity.is_registered(), Err(IdentityError::Unavailable));
    database.initialize(&context).unwrap();
    identity
        .register(Registration {
            business_name: "Test Traders".into(),
            owner_name: "Test Owner".into(),
            login: "owner".into(),
            password: "correct horse battery".to_owned().into(),
        })
        .unwrap();
    identity
        .login("owner", "correct horse battery".to_owned().into())
        .unwrap();
    identity.logout();
}

#[test]
fn a_copy_before_an_update_opens_and_only_the_last_two_stay() {
    let (dir, context) = context();
    let database = adapter();
    // Nothing is open yet, so there is nothing to copy.
    database.copy_before_update().unwrap();
    assert!(!dir.path().join("before-update").exists());
    database.initialize(&context).unwrap();
    let copies = || {
        let mut found: Vec<_> = fs::read_dir(dir.path().join("before-update"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        found.sort();
        found
    };
    database.copy_before_update().unwrap();
    let first = copies();
    fs::write(dir.path().join("before-update/x.db.partial"), "stopped").unwrap();
    database.copy_before_update().unwrap();
    assert_eq!(copies().len(), 2);
    database.copy_before_update().unwrap();
    let left = copies();
    assert_eq!(left.len(), 2);
    assert!(!left.contains(&first[0]), "the oldest goes");

    // The copy is a whole database under the same key.
    database.close();
    assert!(!database.is_open());
    fs::copy(&left[1], dir.path().join(DATABASE_FILE)).unwrap();
    database.reopen().unwrap();
    assert!(database.is_open());
    assert_eq!(database.verify().unwrap().schema_version, 13);
}
