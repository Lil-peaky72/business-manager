//! Seals small secrets, such as keys, with XChaCha20-Poly1305.
//!
//! `context` is bound to the result: opening with any other context fails, so a
//! sealed key cannot be moved to a different place or paired with other facts.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<Vec<u8>>;

/// Slow on purpose: 64 MiB and three passes per guess.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
/// Refuses files that would make opening them exhaust the computer.
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 20;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SealError {
    /// The key or passphrase is wrong, or the sealed data was changed.
    #[error("the key does not open this, or it was changed")]
    CannotOpen,
    #[error("no random numbers are available")]
    NoRandom,
}

/// A secret sealed with a 32-byte key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    nonce: String,
    data: String,
}

/// A secret sealed with a passphrase, with everything needed to open it but that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassphraseSealed {
    memory_kib: u32,
    passes: u32,
    salt: String,
    #[serde(flatten)]
    sealed: Sealed,
}

pub fn random<const N: usize>() -> Result<[u8; N], SealError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| SealError::NoRandom)?;
    Ok(bytes)
}

fn cipher(key: &[u8]) -> Result<XChaCha20Poly1305, SealError> {
    if key.len() != 32 {
        return Err(SealError::CannotOpen);
    }
    Ok(XChaCha20Poly1305::new(Key::from_slice(key)))
}

pub fn seal(key: &[u8], secret: &[u8], context: &[u8]) -> Result<Sealed, SealError> {
    let nonce = random::<24>()?;
    let data = cipher(key)?
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: secret,
                aad: context,
            },
        )
        .map_err(|_| SealError::CannotOpen)?;
    Ok(Sealed {
        nonce: hex::encode(nonce),
        data: hex::encode(data),
    })
}

pub fn open(key: &[u8], sealed: &Sealed, context: &[u8]) -> Result<Secret, SealError> {
    let nonce = hex::decode(&sealed.nonce).map_err(|_| SealError::CannotOpen)?;
    let data = hex::decode(&sealed.data).map_err(|_| SealError::CannotOpen)?;
    if nonce.len() != 24 {
        return Err(SealError::CannotOpen);
    }
    cipher(key)?
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &data,
                aad: context,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| SealError::CannotOpen)
}

fn stretch(
    passphrase: &str,
    salt: &[u8],
    memory: u32,
    passes: u32,
) -> Result<Zeroizing<[u8; 32]>, SealError> {
    let params = Params::new(memory, passes, 1, Some(32)).map_err(|_| SealError::CannotOpen)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| SealError::CannotOpen)?;
    Ok(key)
}

pub fn seal_with_passphrase(
    passphrase: &str,
    secret: &[u8],
    context: &[u8],
) -> Result<PassphraseSealed, SealError> {
    let salt = random::<16>()?;
    let key = stretch(passphrase, &salt, MEMORY_KIB, PASSES)?;
    Ok(PassphraseSealed {
        memory_kib: MEMORY_KIB,
        passes: PASSES,
        salt: hex::encode(salt),
        sealed: seal(key.as_ref(), secret, context)?,
    })
}

pub fn open_with_passphrase(
    passphrase: &str,
    sealed: &PassphraseSealed,
    context: &[u8],
) -> Result<Secret, SealError> {
    if sealed.memory_kib > MAX_MEMORY_KIB || sealed.passes > MAX_PASSES {
        return Err(SealError::CannotOpen);
    }
    let salt = hex::decode(&sealed.salt).map_err(|_| SealError::CannotOpen)?;
    let key = stretch(passphrase, &salt, sealed.memory_kib, sealed.passes)?;
    open(key.as_ref(), &sealed.sealed, context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_with_the_same_key_and_context() {
        let key = random::<32>().unwrap();
        let sealed = seal(&key, b"secret", b"here").unwrap();
        assert_eq!(*open(&key, &sealed, b"here").unwrap(), b"secret");
        assert_eq!(open(&key, &sealed, b"there"), Err(SealError::CannotOpen));
        assert_eq!(open(&[1; 32], &sealed, b"here"), Err(SealError::CannotOpen));
        assert_eq!(open(&[1; 3], &sealed, b"here"), Err(SealError::CannotOpen));
        let mut changed = sealed.clone();
        changed.data.replace_range(
            0..2,
            if &changed.data[0..2] == "00" {
                "01"
            } else {
                "00"
            },
        );
        assert_eq!(open(&key, &changed, b"here"), Err(SealError::CannotOpen));
        // The same secret never looks the same twice.
        assert_ne!(sealed, seal(&key, b"secret", b"here").unwrap());
    }

    #[test]
    fn a_passphrase_opens_what_it_sealed_and_nothing_costs_too_much() {
        let sealed = seal_with_passphrase("correct horse", b"key", b"x").unwrap();
        assert_eq!(
            *open_with_passphrase("correct horse", &sealed, b"x").unwrap(),
            b"key"
        );
        assert_eq!(
            open_with_passphrase("wrong horse", &sealed, b"x"),
            Err(SealError::CannotOpen)
        );
        let greedy = PassphraseSealed {
            memory_kib: u32::MAX,
            ..sealed
        };
        assert_eq!(
            open_with_passphrase("correct horse", &greedy, b"x"),
            Err(SealError::CannotOpen)
        );
    }
}
