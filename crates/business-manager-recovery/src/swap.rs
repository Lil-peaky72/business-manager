//! Puts a prepared database and its key in place of the current ones.
//!
//! The two files must change together, but a computer can stop between two
//! renames. A marker, written only when the new pair is complete and checked,
//! makes the change certain: every start finishes it before opening anything.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{DATABASE_FILE, KEY_FILE, RecoveryError, Result, random_id};

const MARKER: &str = "swap.json";
/// Encrypted copies that exist only while a backup is made or checked.
pub const WORK: &str = "work";

/// A complete, checked pair waiting in its own folder.
#[derive(Debug)]
pub struct Prepared {
    data_dir: PathBuf,
    folder: String,
    aside: String,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    folder: String,
    aside: String,
}

fn sync_folder(path: &Path) {
    // Windows cannot open a folder this way and orders renames in its journal.
    if let Ok(folder) = File::open(path) {
        let _ = folder.sync_all();
    }
}

pub(crate) fn write_durably(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)?;
    if let Some(folder) = path.parent() {
        sync_folder(folder);
    }
    Ok(())
}

impl Prepared {
    pub(crate) fn new(data_dir: &Path) -> Result<Self> {
        let id = random_id()?;
        let prepared = Self {
            data_dir: data_dir.to_owned(),
            folder: format!("new-{}", &id[..12]),
            aside: format!("replaced-{}", &id[..12]),
        };
        fs::create_dir_all(prepared.path())?;
        Ok(prepared)
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.data_dir.join(&self.folder)
    }

    /// Where the current files will be kept.
    pub fn kept_in(&self) -> PathBuf {
        self.data_dir.join(&self.aside)
    }

    /// Replaces the current files. The caller must have closed the database.
    pub fn commit(self) -> Result<PathBuf> {
        let marker = Marker {
            folder: self.folder.clone(),
            aside: self.aside.clone(),
        };
        write_durably(
            &self.data_dir.join(MARKER),
            &serde_json::to_vec(&marker).expect("plain data serialises"),
        )?;
        finish_pending(&self.data_dir)?;
        Ok(self.kept_in())
    }

    /// Throws the prepared copy away. The current files were never touched.
    pub fn discard(self) {
        let _ = fs::remove_dir_all(self.path());
    }
}

/// Removes unfinished copies that a stopped backup or restore left behind. Call
/// it when the program starts, after [`finish_pending`] and before any new work.
pub fn remove_leftovers(data_dir: &Path) {
    // A marker means the folder is still needed.
    if data_dir.join(MARKER).exists() {
        return;
    }
    let _ = fs::remove_dir_all(data_dir.join(WORK));
    let Ok(entries) = fs::read_dir(data_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let unfinished = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix("new-"))
            .is_some_and(|id| id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        if unfinished {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Completes a swap that was interrupted. Safe to call at every start, any
/// number of times. Returns whether there was one.
pub fn finish_pending(data_dir: &Path) -> Result<bool> {
    let marker_path = data_dir.join(MARKER);
    let marker: Marker = match fs::read(&marker_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| RecoveryError::File("the swap marker cannot be read".to_owned()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let plain = |name: &str| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if !plain(&marker.folder) || !plain(&marker.aside) {
        return Err(RecoveryError::File(
            "the swap marker cannot be read".to_owned(),
        ));
    }
    let (new, aside) = (data_dir.join(&marker.folder), data_dir.join(&marker.aside));
    fs::create_dir_all(&aside)?;
    // A new file still waiting means the current one is still the old one.
    if new.join(DATABASE_FILE).exists() {
        for suffix in ["-wal", "-shm"] {
            let name = format!("{DATABASE_FILE}{suffix}");
            if data_dir.join(&name).exists() {
                fs::rename(data_dir.join(&name), aside.join(&name))?;
            }
        }
    }
    for name in [DATABASE_FILE, KEY_FILE] {
        if new.join(name).exists() {
            if data_dir.join(name).exists() {
                fs::rename(data_dir.join(name), aside.join(name))?;
            }
            fs::rename(new.join(name), data_dir.join(name))?;
        }
    }
    sync_folder(data_dir);
    fs::remove_file(&marker_path)?;
    // Both are empty now, unless there was something to keep.
    let _ = fs::remove_dir(&new);
    let _ = fs::remove_dir(&aside);
    Ok(true)
}
