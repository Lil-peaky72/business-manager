//! Signed requests and verified answers.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::wire::{reply_text, request_text};
use crate::{Result, SyncError, random_hex};

const MAX_REPLY_BYTES: u64 = 32 * 1024 * 1024;

pub struct Request {
    pub method: &'static str,
    /// Starts with `/`; includes the query.
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

pub struct Reply {
    pub status: u16,
    /// The `x-bm-signature` header, in hex.
    pub signature: String,
    pub body: Vec<u8>,
}

/// Carries a request to the service. `Err` means no usable answer came back.
pub trait Transport: Send + Sync {
    fn send(&self, request: &Request) -> std::result::Result<Reply, String>;
}

pub struct HttpTransport {
    agent: ureq::Agent,
    base: String,
}

impl HttpTransport {
    /// Only HTTPS is accepted, except for a service on this same computer.
    pub fn new(server_url: &str) -> Result<Self> {
        let base = server_url.trim().trim_end_matches('/').to_owned();
        let host = base
            .strip_prefix("http://")
            .map(|rest| rest.split([':', '/']).next().unwrap_or_default());
        let local = matches!(host, Some("127.0.0.1" | "localhost"));
        if !(base.starts_with("https://") || local) || base.contains(['?', '#', '@', ' ']) {
            return Err(SyncError::Refused {
                code: "invalid_address".into(),
                message: "Enter the full https address of the service.".into(),
            });
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .timeout_connect(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Ok(Self { agent, base })
    }
}

impl Transport for HttpTransport {
    fn send(&self, request: &Request) -> std::result::Result<Reply, String> {
        let mut builder = ureq::http::Request::builder()
            .method(request.method)
            .uri(format!("{}{}", self.base, request.path))
            .header("content-type", "application/json");
        for (name, value) in &request.headers {
            builder = builder.header(*name, value);
        }
        let http = builder
            .body(request.body.as_slice())
            .map_err(|e| e.to_string())?;
        let mut answer = self.agent.run(http).map_err(|e| e.to_string())?;
        let signature = answer
            .headers()
            .get("x-bm-signature")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(MAX_REPLY_BYTES)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        Ok(Reply {
            status,
            signature,
            body,
        })
    }
}

/// Talks to one service as one computer.
pub struct Client {
    transport: Box<dyn Transport>,
    key: SigningKey,
    /// Service time less this computer's time, in seconds.
    clock_offset: AtomicI64,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Failure {
    code: String,
    message: String,
    server_time: i64,
}

impl Client {
    /// `device_key` is this computer's own 32-byte secret, kept by the host.
    pub fn new(transport: Box<dyn Transport>, device_key: &[u8; 32]) -> Self {
        Self {
            transport,
            key: SigningKey::from_bytes(device_key),
            clock_offset: AtomicI64::new(0),
        }
    }

    pub(crate) fn key(&self) -> &SigningKey {
        &self.key
    }

    pub(crate) fn public_key(&self) -> String {
        hex::encode(self.key.verifying_key().to_bytes())
    }

    /// Fetches something whose content proves itself, before any key is trusted.
    pub(crate) fn unsigned_get(&self, path: &str) -> Result<Vec<u8>> {
        let reply = self
            .transport
            .send(&Request {
                method: "GET",
                path: path.to_owned(),
                headers: Vec::new(),
                body: Vec::new(),
            })
            .map_err(SyncError::Offline)?;
        if reply.status == 200 {
            Ok(reply.body)
        } else if reply.status == 401 {
            // The service itself never answers this here; something in front of it does.
            Err(SyncError::Refused {
                code: "not_open".into(),
                message: "The service is not open for your computers yet. On Supabase, switch off “Verify JWT” for the function.".into(),
            })
        } else {
            Err(SyncError::Offline(format!("status {}", reply.status)))
        }
    }

    /// `trusted` checks the service's key against the answer.
    pub(crate) fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        device_id: &str,
        body: &impl Serialize,
        trusted: &VerifyingKey,
    ) -> Result<T> {
        let body = if method == "GET" {
            Vec::new()
        } else {
            serde_json::to_vec(body).map_err(|e| SyncError::Offline(e.to_string()))?
        };
        let mut corrected = false;
        loop {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let time = now + self.clock_offset.load(Ordering::Relaxed);
            let nonce = random_hex(16)?;
            let signature = self
                .key
                .sign(request_text(method, path, time, &nonce, &body).as_bytes());
            let reply = self
                .transport
                .send(&Request {
                    method,
                    path: path.to_owned(),
                    headers: vec![
                        ("x-bm-device", device_id.to_owned()),
                        ("x-bm-time", time.to_string()),
                        ("x-bm-nonce", nonce.clone()),
                        ("x-bm-signature", hex::encode(signature.to_bytes())),
                    ],
                    body: body.clone(),
                })
                .map_err(SyncError::Offline)?;
            // A proxy or an unrelated server cannot produce this signature.
            let signed = hex::decode(&reply.signature)
                .ok()
                .and_then(|bytes| Signature::from_slice(&bytes).ok())
                .is_some_and(|signature| {
                    trusted
                        .verify_strict(
                            reply_text(&nonce, reply.status, &reply.body).as_bytes(),
                            &signature,
                        )
                        .is_ok()
                });
            if !signed {
                return Err(if reply.status >= 500 {
                    SyncError::Offline(format!("status {}", reply.status))
                } else {
                    SyncError::Untrusted
                });
            }
            if reply.status == 200 {
                return serde_json::from_slice(&reply.body)
                    .map_err(|e| SyncError::Offline(format!("unreadable answer: {e}")));
            }
            let failure: Failure = serde_json::from_slice(&reply.body).unwrap_or_default();
            // This computer's clock is wrong. Use the service's time instead;
            // clocks never decide anything about the records themselves.
            if failure.code == "clock" && !corrected {
                corrected = true;
                self.clock_offset
                    .store(failure.server_time - now, Ordering::Relaxed);
                continue;
            }
            return Err(if reply.status >= 500 {
                SyncError::Offline(failure.message)
            } else {
                SyncError::Refused {
                    code: failure.code,
                    message: failure.message,
                }
            });
        }
    }
}
