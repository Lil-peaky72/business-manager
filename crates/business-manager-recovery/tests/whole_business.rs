//! A day of trading survives a backup and a restore to the last shilling.

#[path = "../../business-manager-operations/tests/common/mod.rs"]
mod common;
#[path = "../../business-manager-operations/tests/common/firm.rs"]
mod firm;

use business_manager_db::Database;
use business_manager_recovery::*;
use zeroize::Zeroizing;

struct Unprotected;

impl KeyProtector for Unprotected {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        Ok(protected.to_vec().into())
    }
}

#[test]
fn every_report_is_the_same_after_a_restore() {
    let mut f = firm::firm();
    f.trade();
    let data = f.w.dir.path().to_owned();
    let drive = tempfile::tempdir().unwrap();
    let new = new_code(&mut f.w.db, &f.owner).unwrap();
    confirm_code(&mut f.w.db, &f.owner, &new.id, &new.code).unwrap();
    let settings = BackupSettings {
        folder: drive.path().to_string_lossy().into_owned(),
        every_days: None,
        keep_last: None,
    };
    set_backup_settings(&mut f.w.db, &f.owner, &data, &settings).unwrap();
    let made = back_up(&mut f.w.db, &f.owner, &data, "0.1.0").unwrap();
    let before = serde_json::to_value(f.all_reports()).unwrap();
    assert_eq!(before.as_array().unwrap().len(), 17);

    let pc = tempfile::tempdir().unwrap();
    let file = drive.path().join(made.file_name);
    let (prepared, _) = prepare_restore(&file, &new.code, pc.path(), &Unprotected).unwrap();
    prepared.commit().unwrap();
    let key = std::fs::read(pc.path().join(KEY_FILE)).unwrap();
    f.w.db = Database::open(pc.path().join(DATABASE_FILE), &key).unwrap();
    assert_eq!(serde_json::to_value(f.all_reports()).unwrap(), before);
    f.w.assert_ledger_sound();
    f.sell("sale-000009", "1", "300", Some("300"));
    f.w.assert_ledger_sound();
}
