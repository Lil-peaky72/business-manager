//! The developer's encrypted file.
//!
//! The records are sealed with a random key. That key is sealed twice: with the
//! password, and with a recovery code written on paper. Each change writes a new
//! file beside the old one and swaps them, and the file before is kept.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use business_manager_seal::{
    PassphraseSealed, SealError, Sealed, Secret, open, open_with_passphrase, random, seal,
    seal_with_passphrase,
};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{Place, Register, Result, Settings, VendorError, invalid, refused};

const RECORDS: &[u8] = b"business-manager vendor records";
const PASSWORD: &[u8] = b"business-manager vendor password";
const CODE: &[u8] = b"business-manager vendor recovery code";
const MIN_PASSWORD: usize = 12;
const MAX_FILE: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contents {
    version: u32,
    username: String,
    by_password: PassphraseSealed,
    by_code: PassphraseSealed,
    records: Sealed,
}

/// The open file. Dropping it forgets the keys.
pub struct Vault {
    path: PathBuf,
    username: String,
    by_password: PassphraseSealed,
    by_code: PassphraseSealed,
    key: Secret,
    pub(crate) register: Register,
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.register.zeroize();
    }
}

impl From<SealError> for VendorError {
    fn from(error: SealError) -> Self {
        Self::File(error.to_string())
    }
}
fn file_error(error: std::io::Error) -> VendorError {
    VendorError::File(error.to_string())
}

fn check_password(password: &str) -> Result<()> {
    let length = password.chars().count();
    if !(MIN_PASSWORD..=512).contains(&length) {
        return Err(invalid(
            "password",
            format!("Use at least {MIN_PASSWORD} characters. A few words are easy to remember."),
        ));
    }
    Ok(())
}

fn clean_username(username: &str) -> Result<String> {
    let username = username.trim().to_lowercase();
    if username.is_empty() || username.len() > 254 || username.chars().any(char::is_whitespace) {
        return Err(invalid(
            "username",
            "Enter your email address as the username.",
        ));
    }
    Ok(username)
}

/// Without letters that look like digits. 160 bits, in eight groups.
fn new_code() -> Result<Zeroizing<String>> {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let bytes = Zeroizing::new(random::<32>()?);
    let mut code = Zeroizing::new(String::with_capacity(39));
    for (at, byte) in bytes.iter().enumerate() {
        if at > 0 && at % 4 == 0 {
            code.push('-');
        }
        code.push(char::from(ALPHABET[usize::from(byte & 31)]));
    }
    Ok(code)
}
fn plain_code(code: &str) -> Zeroizing<String> {
    Zeroizing::new(
        code.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect(),
    )
}

fn load(path: &Path) -> Result<Contents> {
    if fs::metadata(path).map_err(file_error)?.len() > MAX_FILE {
        return Err(VendorError::File("it is too large".to_owned()));
    }
    serde_json::from_slice(&fs::read(path).map_err(file_error)?)
        .map_err(|_| VendorError::File("it is damaged".to_owned()))
}

impl Vault {
    /// Whose file this is; `None` before the first use.
    pub fn owner(path: &Path) -> Result<Option<String>> {
        if path.exists() {
            Ok(Some(load(path)?.username))
        } else {
            Ok(None)
        }
    }

    /// Makes the signing key and an empty register. Answers with the recovery
    /// code, which is shown once and stored nowhere.
    pub fn create(
        path: &Path,
        username: &str,
        password: &str,
    ) -> Result<(Self, Zeroizing<String>)> {
        if path.exists() {
            // Replacing it would lose the key every customer's licence depends on.
            return Err(refused(
                "The licence manager is already set up on this computer.",
            ));
        }
        let username = clean_username(username)?;
        check_password(password)?;
        let key = Zeroizing::new(random::<32>()?.to_vec());
        let code = new_code()?;
        let seed = Zeroizing::new(random::<32>()?);
        let vault = Self {
            path: path.to_owned(),
            by_password: seal_with_passphrase(password, &key, PASSWORD)?,
            by_code: seal_with_passphrase(&plain_code(&code), &key, CODE)?,
            register: Register {
                seed: hex::encode(seed.as_ref()),
                settings: Settings {
                    contact: username.clone(),
                    phone: String::new(),
                    trial_days: Some(14),
                    place: Place::Nowhere,
                },
                customers: Vec::new(),
            },
            username,
            key,
        };
        vault.save()?;
        Ok((vault, code))
    }

    fn unlock(path: &Path, contents: Contents, key: Secret) -> Result<Self> {
        let records = open(&key, &contents.records, RECORDS)
            .map_err(|_| VendorError::File("it was changed or is damaged".to_owned()))?;
        Ok(Self {
            path: path.to_owned(),
            register: serde_json::from_slice(&records)
                .map_err(|_| VendorError::File("it was written by a newer version".to_owned()))?,
            username: contents.username,
            by_password: contents.by_password,
            by_code: contents.by_code,
            key,
        })
    }

    pub fn open(path: &Path, username: &str, password: &str) -> Result<Self> {
        let contents = load(path)?;
        // The slow check runs either way, so the answer tells nothing.
        let key = open_with_passphrase(password, &contents.by_password, PASSWORD);
        match (key, clean_username(username)) {
            (Ok(key), Ok(name)) if name == contents.username => Self::unlock(path, contents, key),
            _ => Err(VendorError::WrongPassword),
        }
    }

    /// Opens with the recovery code and sets a new password.
    pub fn recover(path: &Path, code: &str, new_password: &str) -> Result<Self> {
        check_password(new_password)?;
        let contents = load(path)?;
        let key = open_with_passphrase(&plain_code(code), &contents.by_code, CODE)
            .map_err(|_| VendorError::WrongCode)?;
        let mut vault = Self::unlock(path, contents, key)?;
        vault.set_password(new_password)?;
        Ok(vault)
    }

    pub fn change_password(&mut self, current: &str, new: &str) -> Result<()> {
        check_password(new)?;
        open_with_passphrase(current, &self.by_password, PASSWORD)
            .map_err(|_| invalid("current", "The current password is not right."))?;
        self.set_password(new)
    }

    fn set_password(&mut self, password: &str) -> Result<()> {
        let sealed = seal_with_passphrase(password, &self.key, PASSWORD)?;
        let before = std::mem::replace(&mut self.by_password, sealed);
        self.save().inspect_err(|_| self.by_password = before)
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    /// Replaces the file only once the new one is complete on the disk.
    pub(crate) fn save(&self) -> Result<()> {
        let records = Zeroizing::new(
            serde_json::to_vec(&self.register).map_err(|e| VendorError::File(e.to_string()))?,
        );
        let contents = Contents {
            version: 1,
            username: self.username.clone(),
            by_password: self.by_password.clone(),
            by_code: self.by_code.clone(),
            records: seal(&self.key, &records, RECORDS)?,
        };
        let folder = self.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder).map_err(file_error)?;
        let fresh = self.path.with_extension("new");
        let mut file = File::create(&fresh).map_err(file_error)?;
        file.write_all(&serde_json::to_vec(&contents).expect("plain data serialises"))
            .and_then(|()| file.sync_all())
            .map_err(file_error)?;
        drop(file);
        if self.path.exists() {
            fs::copy(&self.path, self.path.with_extension("previous")).map_err(file_error)?;
        }
        fs::rename(&fresh, &self.path).map_err(file_error)
    }

    /// Puts a copy in a folder, such as a USB drive. It stays encrypted, and
    /// opens on another computer with the same password or the recovery code.
    pub fn save_copy(&self, folder: &Path) -> Result<PathBuf> {
        if !folder.is_dir() {
            return Err(invalid("folder", "Choose a folder that exists."));
        }
        let target = folder.join(format!("Licence Manager {}.bmvault", crate::today()));
        if target == self.path {
            return Err(invalid(
                "folder",
                "Choose another folder than the program's own.",
            ));
        }
        fs::copy(&self.path, &target).map_err(file_error)?;
        Ok(target)
    }

    /// Takes a copy into use on a computer that has none, after proving it opens.
    pub fn bring_in(path: &Path, copy: &Path, username: &str, password: &str) -> Result<Self> {
        if path.exists() {
            return Err(refused(
                "The licence manager is already set up on this computer.",
            ));
        }
        let mut vault = Self::open(copy, username, password)?;
        vault.path = path.to_owned();
        vault.save()?;
        Ok(vault)
    }
}
