//! Host key provider for the database crate (see DATABASE_INTERFACE.md).
//! The 32-byte key is stored only in OS-protected form and never leaves Rust.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use zeroize::Zeroizing;

pub const KEY_LENGTH: usize = 32;

pub use business_manager_recovery::KeyProtector;

/// This computer's own signing key, for the central service and the licence.
///
/// It names this installation, so it is never part of a backup. If Windows can
/// no longer open it, a new one would not be recognised; the caller must say so
/// instead of replacing it.
pub fn device_key(path: &Path, protector: &dyn KeyProtector) -> Result<[u8; KEY_LENGTH], String> {
    let stored = match fs::read(path) {
        Ok(protected) => protector.unprotect(&protected)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut key = Zeroizing::new(vec![0u8; KEY_LENGTH]);
            getrandom::fill(&mut key).map_err(|e| e.to_string())?;
            write_durably(path, &protector.protect(&key)?).map_err(|e| e.to_string())?;
            key
        }
        Err(e) => return Err(e.to_string()),
    };
    stored
        .as_slice()
        .try_into()
        .map_err(|_| "the device key has the wrong length".to_owned())
}

/// Reads the existing key, or creates one if there is no database yet.
///
/// A key is never replaced: a new key cannot open an existing database, and
/// overwriting the old file would destroy the only way to recover it.
pub fn load_or_create(
    key_path: &Path,
    database_path: &Path,
    protector: &dyn KeyProtector,
) -> Result<Zeroizing<Vec<u8>>, String> {
    match fs::read(key_path) {
        Ok(protected) => {
            if !database_path.try_exists().map_err(|e| e.to_string())? {
                return Err(
                    "protected database key exists but the database file is missing; refusing to create an empty database"
                        .into(),
                );
            }
            let key = protector.unprotect(&protected)?;
            if key.len() != KEY_LENGTH {
                return Err("stored key has the wrong length".into());
            }
            Ok(key)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if database_path.try_exists().map_err(|e| e.to_string())? {
                return Err("database exists but its key file is missing".into());
            }
            let mut key = Zeroizing::new(vec![0u8; KEY_LENGTH]);
            getrandom::fill(&mut key).map_err(|e| e.to_string())?;
            let protected = protector.protect(&key)?;
            write_durably(key_path, &protected).map_err(|e| e.to_string())?;
            Ok(key)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// The key must be on disk before any data is encrypted with it.
pub(crate) fn write_durably(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

pub fn platform_protector() -> Box<dyn KeyProtector> {
    #[cfg(windows)]
    return Box::new(dpapi::Dpapi);
    #[cfg(target_os = "android")]
    return Box::new(phone::KeyStore);
    #[cfg(not(any(windows, target_os = "android")))]
    return Box::new(Unsupported);
}

/// There is deliberately no plaintext fallback on other platforms.
#[cfg(not(any(windows, target_os = "android")))]
struct Unsupported;

#[cfg(not(any(windows, target_os = "android")))]
impl KeyProtector for Unsupported {
    fn protect(&self, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("no OS key protection is implemented for this platform".into())
    }
    fn unprotect(&self, _: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        Err("no OS key protection is implemented for this platform".into())
    }
}

/// The key store of the phone, scoped to this app on this phone.
#[cfg(target_os = "android")]
mod phone {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use zeroize::Zeroizing;

    use super::KeyProtector;

    pub struct KeyStore;

    impl KeyProtector for KeyStore {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            let locked = tauri_plugin_phone::protect(STANDARD.encode(plain))?;
            STANDARD.decode(locked).map_err(|e| e.to_string())
        }
        fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
            let plain = Zeroizing::new(tauri_plugin_phone::unprotect(STANDARD.encode(protected))?);
            STANDARD
                .decode(plain.as_str())
                .map(Zeroizing::new)
                .map_err(|e| e.to_string())
        }
    }
}

/// Windows DPAPI, scoped to the signed-in Windows account.
#[cfg(windows)]
mod dpapi {
    use std::ptr;

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::{Zeroize, Zeroizing};

    use super::KeyProtector;

    pub struct Dpapi;

    fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len()).map_err(|e| e.to_string())?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }

    /// Copies a DPAPI output buffer, wipes it and releases it.
    ///
    /// # Safety
    /// `output` must have been filled by a successful DPAPI call.
    unsafe fn take(output: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = bytes.to_vec();
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        copy
    }

    impl KeyProtector for Dpapi {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            let input = blob(plain)?;
            let mut output = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            // SAFETY: input points to `plain` for the duration of the call, and
            // DPAPI does not write through it.
            unsafe {
                if CryptProtectData(
                    &input,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                ) == 0
                {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                Ok(take(output))
            }
        }

        fn unprotect(&self, protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
            let input = blob(protected)?;
            let mut output = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            // SAFETY: as above.
            unsafe {
                if CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                ) == 0
                {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                Ok(Zeroizing::new(take(output)))
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn dpapi_round_trips_and_rejects_tampering() {
            let mut protected = Dpapi.protect(&[7u8; 32]).unwrap();
            assert_ne!(protected, vec![7u8; 32]);
            assert_eq!(*Dpapi.unprotect(&protected).unwrap(), vec![7u8; 32]);
            let last = protected.len() - 1;
            protected[last] ^= 1;
            assert!(Dpapi.unprotect(&protected).is_err());
        }
    }
}
