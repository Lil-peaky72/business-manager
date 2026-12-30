//! How an approval travels by itself: as a sealed file at an address the vendor
//! chose, which the customer's program looks at now and then.
//!
//! The place needs no trust and no secrets of its own. The file's name and key
//! come from the business's random id, so a visitor learns neither whose licence
//! it is nor what it says, and the licence inside is signed as always. The
//! program only reads: nothing about the business is sent.

use business_manager_seal::{SealError, Sealed, open, seal};
use sha2::{Digest, Sha256};

const CONTEXT: &[u8] = b"business-manager licence parcel";

fn derived(purpose: &str, business_id: &str) -> [u8; 32] {
    Sha256::digest(format!("business-manager licence {purpose}\n{business_id}")).into()
}

/// The file's name, the same on both sides.
pub fn name(business_id: &str) -> String {
    format!("{}.json", &hex::encode(derived("name", business_id))[..40])
}

pub fn write(business_id: &str, licence_text: &str) -> Result<String, SealError> {
    let sealed = seal(
        &derived("key", business_id),
        licence_text.as_bytes(),
        CONTEXT,
    )?;
    Ok(serde_json::to_string(&sealed).expect("plain data serialises"))
}

/// The licence text inside. Who signed it is checked when it is stored.
pub fn read(business_id: &str, content: &[u8]) -> Option<String> {
    let sealed: Sealed = serde_json::from_slice(content).ok()?;
    let text = open(&derived("key", business_id), &sealed, CONTEXT).ok()?;
    String::from_utf8(text.to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_business_it_is_for_can_open_it() {
        let parcel = write("business-a", "BML1.licence").unwrap();
        assert!(!parcel.contains("BML1") && !name("business-a").contains("business"));
        assert_eq!(
            read("business-a", parcel.as_bytes()).as_deref(),
            Some("BML1.licence")
        );
        assert_eq!(read("business-b", parcel.as_bytes()), None);
        assert_eq!(read("business-a", b"404: Not Found"), None);
        assert_ne!(name("business-a"), name("business-b"));
    }
}
