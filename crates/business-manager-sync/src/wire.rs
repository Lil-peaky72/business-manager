//! What travels, and exactly which bytes are signed.

use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireEvent {
    pub event_id: String,
    pub stream_id: String,
    pub epoch: i64,
    pub seq: i64,
    #[serde(rename = "type")]
    pub event_type: String,
    pub schema_version: i64,
    /// This computer's clock. Shown to people, never used to decide order.
    pub occurred_at: String,
    /// JSON text, sent exactly as it was hashed.
    pub payload: String,
    pub payload_hash: String,
    #[serde(default)]
    pub signature: String,
}

impl WireEvent {
    pub(crate) fn signed_text(&self, business_id: &str) -> String {
        format!(
            "BM-EVENT-1\n{business_id}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            self.stream_id,
            self.epoch,
            self.seq,
            self.event_id,
            self.event_type,
            self.schema_version,
            self.occurred_at,
            self.payload_hash
        )
    }

    pub(crate) fn sign(mut self, business_id: &str, key: &SigningKey) -> Self {
        self.signature = hex::encode(
            key.sign(self.signed_text(business_id).as_bytes())
                .to_bytes(),
        );
        self
    }

    /// The payload is the one that was hashed.
    pub(crate) fn is_intact(&self) -> bool {
        sha256_hex(self.payload.as_bytes()) == self.payload_hash
    }
}

pub(crate) fn request_text(
    method: &str,
    path: &str,
    time: i64,
    nonce: &str,
    body: &[u8],
) -> String {
    format!(
        "BM-REQUEST-1\n{method}\n{path}\n{time}\n{nonce}\n{}",
        sha256_hex(body)
    )
}

pub(crate) fn reply_text(nonce: &str, status: u16, body: &[u8]) -> String {
    format!("BM-REPLY-1\n{nonce}\n{status}\n{}", sha256_hex(body))
}
