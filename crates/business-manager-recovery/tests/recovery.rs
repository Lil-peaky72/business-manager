//! Losing computers, codes, power and good luck, on real encrypted files.

#[path = "../../business-manager-operations/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use business_manager_db::Database;
use business_manager_identity::Identity;
use business_manager_operations::stock::{self, DocumentType};
use business_manager_operations::{OpsError, context, insight};
use business_manager_recovery::*;
use common::*;
use zeroize::Zeroizing;

/// Stands in for Windows: another `Os` cannot open what this one protected.
struct Os(u8);

impl KeyProtector for Os {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok([
            &[self.0],
            plain
                .iter()
                .map(|b| b ^ self.0)
                .collect::<Vec<_>>()
                .as_slice(),
        ]
        .concat())
    }
    fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        match protected.split_first() {
            Some((id, rest)) if *id == self.0 => {
                Ok(Zeroizing::new(rest.iter().map(|b| b ^ self.0).collect()))
            }
            _ => Err("protected for another computer".into()),
        }
    }
}

const PC: Os = Os(0x51);

struct Shop {
    w: World,
    drive: tempfile::TempDir,
    code: String,
    location: String,
    unit: String,
    product: String,
}

impl Shop {
    fn data(&self) -> &Path {
        self.w.dir.path()
    }
    fn receive(&mut self, request: &str, quantity: &str) -> String {
        stock::create_document(
            &mut self.w.db,
            &self.w.owner,
            request,
            &document(
                DocumentType::Receipt,
                &self.location,
                vec![line(&self.unit, quantity)],
            ),
        )
        .unwrap()
        .number
    }
    fn back_up(&mut self) -> PathBuf {
        let data = self.data().to_owned();
        let made = back_up(&mut self.w.db, &self.w.owner, &data, "0.1.0").unwrap();
        Path::new(&made.folder).join(made.file_name)
    }
    fn settings(&mut self, every_days: Option<u32>, keep_last: Option<u32>) {
        let data = self.data().to_owned();
        let folder = self.drive.path().to_string_lossy().into_owned();
        set_backup_settings(
            &mut self.w.db,
            &self.w.owner,
            &data,
            &BackupSettings {
                folder,
                every_days,
                keep_last,
            },
        )
        .unwrap();
    }
}

fn shop() -> Shop {
    let mut w = world();
    fs::write(w.dir.path().join(KEY_FILE), PC.protect(&KEY).unwrap()).unwrap();
    let branch = w.main_branch();
    let location = w.location(&branch, "Store");
    let (product, unit, _) = w.product("SODA");
    let code = new_code(&mut w.db, &w.owner).unwrap();
    confirm_code(&mut w.db, &w.owner, &code.id, &code.code.to_lowercase()).unwrap();
    let mut shop = Shop {
        w,
        drive: tempfile::tempdir().unwrap(),
        code: code.code,
        location,
        unit,
        product,
    };
    shop.settings(None, None);
    shop
}

/// Opens a data folder the way the program does at start.
fn start(data: &Path, os: &Os) -> Database {
    finish_pending(data).unwrap();
    let key = os
        .unprotect(&fs::read(data.join(KEY_FILE)).unwrap())
        .unwrap();
    Database::open(data.join(DATABASE_FILE), &key).unwrap()
}

#[test]
fn a_lost_computer_is_replaced_with_the_file_and_the_code() {
    let mut s = shop();
    let before = s.receive("receive-0001", "30");
    let file = s.back_up();
    let lost = s.receive("receive-0002", "5");
    assert_ne!(before, lost);

    // Nothing readable leaks from the file.
    let bytes = fs::read(&file).unwrap();
    for secret in [
        &b"Test Traders"[..],
        b"Product SODA",
        b"SQLite format",
        &KEY,
    ] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret));
    }
    let manifest = inspect(&file).unwrap();
    assert_eq!(manifest.business_id, s.w.owner.business_id);

    // A new computer with nothing on it but the program.
    let new_pc = tempfile::tempdir().unwrap();
    let other = Os(0x77);
    let data = new_pc.path().join("data");
    let details = open_backup(&file, &s.code, &data).unwrap();
    assert_eq!(
        (details.business_name.as_str(), details.products),
        ("Test Traders", 1)
    );
    let (prepared, report) = prepare_restore(&file, &s.code, &data, &other).unwrap();
    assert!(!report.must_catch_up);
    prepared.commit().unwrap();
    let mut db = start(&data, &other);

    let stock_at = |db: &Database| {
        stock::list_balances(db, &s.w.owner, &stock::BalanceFilter::default())
            .unwrap()
            .items
            .into_iter()
            .find(|b| b.product_id == s.product)
            .unwrap()
            .on_hand
    };
    assert_eq!(stock_at(&db), "30");
    // The lost number is not given to different goods.
    let next = stock::create_document(
        &mut db,
        &s.w.owner,
        "receive-0003",
        &document(DocumentType::Receipt, &s.location, vec![line(&s.unit, "1")]),
    )
    .unwrap()
    .number;
    assert_ne!(next, lost);
    assert!(next.starts_with(&report.number_prefix.unwrap()));
    let mut restored = World {
        dir: new_pc,
        db,
        owner: s.w.owner.clone(),
    };
    restored.assert_ledger_sound();
    assert_eq!(restored.audit_count("backup.restored"), 1);

    // The restored copy can be backed up and opened with the same code again.
    let made = back_up(&mut restored.db, &restored.owner, &data, "0.1.0").unwrap();
    open_backup(
        &Path::new(&made.folder).join(made.file_name),
        &s.code,
        &data,
    )
    .unwrap();
    // The password still works, and nobody was signed in by the restore.
    drop(restored.db);
    let key = other
        .unprotect(&fs::read(data.join(KEY_FILE)).unwrap())
        .unwrap();
    assert_ne!(*key, KEY, "a restored database has its own key");
    let identity = Identity::new(Mutex::new(
        Database::open(data.join(DATABASE_FILE), &key).unwrap(),
    ))
    .unwrap();
    assert!(identity.current_session().is_err());
    identity
        .login("owner", "correct horse battery".to_owned().into())
        .unwrap();
}

#[test]
fn a_wrong_code_or_any_changed_byte_is_refused_and_leaves_nothing_behind() {
    let mut s = shop();
    s.receive("receive-0001", "3");
    let file = s.back_up();
    let pc = tempfile::tempdir().unwrap();
    let work = pc.path().join("w");
    refused!(
        open_backup(&file, "0000-0000", &work),
        RecoveryError::WrongCode
    );
    refused!(
        prepare_restore(&file, "", &work, &PC),
        RecoveryError::WrongCode
    );

    let good = fs::read(&file).unwrap();
    let bad = pc.path().join("bad.bmbackup");
    let header = 14 + u32::from_be_bytes(good[10..14].try_into().unwrap()) as usize;
    let mut places: Vec<usize> = (0..header).step_by(97).collect();
    places.extend([
        header,
        header + 20,
        header + 5000,
        good.len() / 2,
        good.len() - 1,
    ]);
    for at in places {
        let mut changed = good.clone();
        changed[at] ^= 1;
        fs::write(&bad, &changed).unwrap();
        assert!(
            open_backup(&bad, &s.code, &work).is_err(),
            "byte {at} was not noticed"
        );
    }
    for length in [
        0,
        5,
        12,
        header - 1,
        header,
        good.len() - 4096,
        good.len() - 1,
    ] {
        fs::write(&bad, &good[..length]).unwrap();
        refused!(open_backup(&bad, &s.code, &work), RecoveryError::Damaged);
    }
    let mut longer = good.clone();
    longer.push(0);
    fs::write(&bad, &longer).unwrap();
    refused!(
        prepare_restore(&bad, &s.code, &work, &PC),
        RecoveryError::Damaged
    );
    assert_eq!(
        fs::read_dir(&work).unwrap().count(),
        0,
        "work files were left behind"
    );
}

#[test]
fn stopping_at_any_moment_leaves_the_old_or_the_new_records() {
    let mut s = shop();
    s.receive("receive-0001", "30");
    let file = s.back_up();
    s.receive("receive-0002", "5");
    drop(std::mem::replace(
        &mut s.w.db,
        Database::open_in_memory(&KEY).unwrap(),
    ));
    let count = |db: &Database| -> i64 {
        db.read(|c| c.query_row("SELECT count(*) FROM stock_document", [], |r| r.get(0)))
            .unwrap()
    };

    let (prepared, _) = prepare_restore(&file, &s.code, s.data(), &PC).unwrap();
    // Until it is committed, the current records are the ones that open.
    assert_eq!(count(&start(s.data(), &PC)), 2);
    // A log left by a crash belongs to the old database, never to the new one.
    fs::write(s.data().join("business.db-wal"), b"old log").unwrap();
    let new = fs::read_dir(s.data())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("new-"))
        .unwrap();
    let kept = prepared.kept_in();
    let marker = format!(
        r#"{{"folder":"{}","aside":"{}"}}"#,
        new.file_name().unwrap().to_string_lossy(),
        kept.file_name().unwrap().to_string_lossy()
    );
    let data = s.data().to_owned();
    let moves: Vec<(PathBuf, PathBuf)> = vec![
        (data.join("business.db-wal"), kept.join("business.db-wal")),
        (data.join(DATABASE_FILE), kept.join(DATABASE_FILE)),
        (new.join(DATABASE_FILE), data.join(DATABASE_FILE)),
        (data.join(KEY_FILE), kept.join(KEY_FILE)),
        (new.join(KEY_FILE), data.join(KEY_FILE)),
    ];
    // Stop after each rename in turn, then start again.
    for stopped_after in 0..=moves.len() {
        let trial = tempfile::tempdir().unwrap();
        let at = |p: &Path| trial.path().join(p.strip_prefix(&data).unwrap());
        for (from, _) in &moves {
            fs::create_dir_all(at(from).parent().unwrap()).unwrap();
            fs::copy(from, at(from)).unwrap();
        }
        fs::write(trial.path().join("swap.json"), &marker).unwrap();
        fs::create_dir_all(at(&kept)).unwrap();
        for (from, to) in &moves[..stopped_after] {
            fs::rename(at(from), at(to)).unwrap();
        }
        assert_eq!(
            count(&start(trial.path(), &PC)),
            1,
            "stopped after {stopped_after}"
        );
        assert!(
            at(&kept).join(DATABASE_FILE).is_file(),
            "the old records are kept"
        );
        assert!(at(&kept).join(KEY_FILE).is_file());
        assert!(!finish_pending(trial.path()).unwrap());
    }
    prepared.commit().unwrap();
    assert_eq!(count(&start(s.data(), &PC)), 1);

    // A restore that never reached its commit is cleared away at the next start.
    let (abandoned, _) = prepare_restore(&file, &s.code, s.data(), &PC).unwrap();
    drop(abandoned);
    fs::create_dir_all(s.data().join(WORK)).unwrap();
    let names = |data: &Path| -> Vec<String> {
        fs::read_dir(data)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    fs::write(s.data().join("swap.json"), "{}").unwrap();
    remove_leftovers(s.data());
    assert!(names(s.data()).iter().any(|n| n.starts_with("new-")));
    fs::remove_file(s.data().join("swap.json")).unwrap();
    remove_leftovers(s.data());
    let left = names(s.data());
    assert!(!left.iter().any(|n| n.starts_with("new-") || n == WORK));
    assert!(left.iter().any(|n| n.starts_with("replaced-")));
    assert_eq!(count(&start(s.data(), &PC)), 1);
}

#[test]
fn the_key_changes_and_the_old_one_stops_working() {
    let mut s = shop();
    s.receive("receive-0001", "30");
    let prepared = prepare_rotation(&mut s.w.db, &s.w.owner, s.w.dir.path(), &PC).unwrap();
    drop(std::mem::replace(
        &mut s.w.db,
        Database::open_in_memory(&KEY).unwrap(),
    ));
    let kept = prepared.commit().unwrap();
    s.w.db = start(s.data(), &PC);
    assert!(Database::open(s.data().join(DATABASE_FILE), &KEY).is_err());
    assert!(Database::open(kept.join(DATABASE_FILE), &KEY).is_ok());
    s.receive("receive-0002", "1");
    assert_eq!(s.w.on_hand(&s.location.clone(), &s.product.clone()), "31");
    s.w.assert_ledger_sound();
    // Backups do not depend on the database key.
    let file = s.back_up();
    open_backup(&file, &s.code, &s.data().join("work")).unwrap();
}

#[test]
fn a_new_code_replaces_the_old_one_only_when_it_was_typed_back() {
    let mut s = shop();
    let first = s.back_up();
    let new = new_code(&mut s.w.db, &s.w.owner).unwrap();
    refused!(
        confirm_code(&mut s.w.db, &s.w.owner, &new.id, &s.code),
        RecoveryError::Records(OpsError::Invalid { .. })
    );
    let work = s.data().join("work");
    let second = s.back_up();
    open_backup(&second, &s.code, &work).unwrap();
    confirm_code(&mut s.w.db, &s.w.owner, &new.id, &new.code).unwrap();
    let third = s.back_up();
    open_backup(&third, &new.code, &work).unwrap();
    refused!(
        open_backup(&third, &s.code, &work),
        RecoveryError::WrongCode
    );
    // Earlier files keep their earlier code, and the list says so.
    open_backup(&first, &s.code, &work).unwrap();
    let now = status(&s.w.db, &s.w.owner, s.data()).unwrap();
    assert_eq!(
        now.backups
            .iter()
            .map(|b| b.current_code)
            .collect::<Vec<_>>(),
        [true, false, false]
    );
    // The code itself is nowhere in the records.
    let stored: i64 =
        s.w.db
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM recovery_key WHERE sealed LIKE '%'||?1||'%'",
                    [&new.code],
                    |r| r.get(0),
                )
            })
            .unwrap();
    assert_eq!(stored, 0);
}

#[test]
fn a_forgotten_password_is_reset_with_the_code_only() {
    let mut s = shop();
    refused!(
        reset_owner_password(&mut s.w.db, "1111-2222", "a new long password"),
        RecoveryError::Records(OpsError::Invalid { .. })
    );
    refused!(
        reset_owner_password(&mut s.w.db, &s.code, "short"),
        RecoveryError::Records(OpsError::Invalid { .. })
    );
    reset_owner_password(&mut s.w.db, &s.code, "a new long password").unwrap();
    assert_eq!(s.w.audit_count("recovery.password_reset"), 1);
    s.w.assert_ledger_sound();
    let identity =
        Identity::new(Mutex::new(Database::open(path(&s.w.dir), &KEY).unwrap())).unwrap();
    assert!(
        identity
            .login("owner", "correct horse battery".to_owned().into())
            .is_err()
    );
    identity
        .login("owner", "a new long password".to_owned().into())
        .unwrap();
}

#[test]
fn only_the_owner_and_only_with_a_code_and_a_folder() {
    let mut w = world();
    let data = w.dir.path().to_owned();
    refused!(
        back_up(&mut w.db, &w.owner, &data, "0.1.0"),
        RecoveryError::Records(OpsError::Conflict(_))
    );
    let staff = w.staff("mary", "Store Manager", None);
    refused!(
        new_code(&mut w.db, &staff),
        RecoveryError::Records(OpsError::Denied { .. })
    );
    refused!(
        back_up(&mut w.db, &staff, &data, "0.1.0"),
        RecoveryError::Records(OpsError::Denied { .. })
    );
    refused!(
        status(&w.db, &staff, &data),
        RecoveryError::Records(OpsError::Denied { .. })
    );
    refused!(
        prepare_rotation(&mut w.db, &staff, &data, &PC),
        RecoveryError::Records(OpsError::Denied { .. })
    );
    let outside = tempfile::tempdir().unwrap();
    refused!(
        export_everything(&mut w.db, &staff, &data, &outside.path().to_string_lossy()),
        RecoveryError::Records(OpsError::Denied { .. })
    );
    for folder in ["", "relative", "/no/such/folder", &*data.to_string_lossy()] {
        let input = BackupSettings {
            folder: folder.into(),
            every_days: None,
            keep_last: None,
        };
        refused!(
            set_backup_settings(&mut w.db, &w.owner, &data, &input),
            RecoveryError::Records(OpsError::Invalid { .. })
        );
    }
    assert!(!is_due(&w.db).unwrap());
}

#[test]
fn scheduled_backups_run_when_due_and_keep_what_the_owner_chose() {
    let mut s = shop();
    let data = s.data().to_owned();
    // Off until the owner sets a frequency.
    assert!(
        run_scheduled(&mut s.w.db, &data, "0.1.0")
            .unwrap()
            .is_none()
    );
    s.settings(Some(1), Some(2));
    // A stranger's file with a similar name is never touched.
    let theirs = s
        .drive
        .path()
        .join("Business Manager 2020-01-01 00-00-00 aaaaaa.bmbackup");
    fs::write(&theirs, b"mine").unwrap();
    assert!(
        run_scheduled(&mut s.w.db, &data, "0.1.0")
            .unwrap()
            .unwrap()
            .automatic
    );
    assert!(
        run_scheduled(&mut s.w.db, &data, "0.1.0")
            .unwrap()
            .is_none(),
        "not due again today"
    );
    let first = status(&s.w.db, &s.w.owner, &data).unwrap().backups[0].clone();
    s.back_up();
    assert!(Path::new(&first.folder).join(&first.file_name).is_file());
    s.back_up();
    assert!(!Path::new(&first.folder).join(&first.file_name).is_file());
    let now = status(&s.w.db, &s.w.owner, &data).unwrap();
    assert!(now.backups.len() == 2 && now.backups.iter().all(|b| b.found) && !now.overdue);
    assert!(theirs.is_file());
    assert_eq!(
        fs::read_dir(s.drive.path()).unwrap().count(),
        3,
        "no partial files remain"
    );

    // An unreachable drive is reported and shown as overdue.
    let alert = |s: &Shop| {
        insight::alerts(&s.w.db, &s.w.owner)
            .unwrap()
            .iter()
            .any(|a| a.kind == "backup_due")
    };
    assert!(!alert(&s));
    let gone = s.drive.path().to_owned();
    fs::remove_dir_all(&gone).unwrap();
    refused!(
        back_up(&mut s.w.db, &s.w.owner, &data, "0.1.0"),
        RecoveryError::Records(OpsError::Conflict(_))
    );
    assert!(
        s.w.db
            .transaction(|tx| tx.execute("DELETE FROM backup_record", []))
            .is_err()
    );
    assert!(
        s.w.db
            .transaction(|tx| tx.execute(
                "UPDATE backup_record SET created_at='2020-01-01T00:00:00.000Z'",
                []
            ))
            .is_err()
    );
}

#[test]
fn every_record_can_be_taken_out_without_secrets() {
    let mut s = shop();
    s.receive("receive-0001", "30");
    let data = s.data().to_owned();
    let folder = s.drive.path().to_string_lossy().into_owned();
    let done = export_everything(&mut s.w.db, &s.w.owner, &data, &folder).unwrap();
    assert_eq!(done.files, 58);
    let made = Path::new(&done.folder);
    assert!(made.join(WORKBOOK).is_file());
    let read = |name: &str| fs::read_to_string(made.join(COMPLETE_COPY).join(name)).unwrap();
    assert!(read("product.csv").contains("Product SODA"));
    assert_eq!(read("stock_movement.csv").lines().count(), 2);
    let users = read("app_user.csv");
    assert!(
        users.contains("Test Owner") && !users.contains("password") && !users.contains("argon2")
    );
    let about = fs::read_to_string(made.join("READ ME.txt")).unwrap();
    assert!(about.contains("NOT LOCKED") && about.contains(WORKBOOK));
    assert_eq!(s.w.audit_count("backup.records_exported"), 1);
    let _ = context::my_permissions(&s.w.db, &s.w.owner).unwrap();
}
