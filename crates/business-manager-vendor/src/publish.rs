//! Putting approvals where customers' programs look for them.

use std::fs;
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::{Place, Result, VendorError, invalid, refused};

const GITHUB: &str = "https://api.github.com";

/// One sealed approval. The name and content tell a stranger nothing.
pub struct Parcel {
    pub customer_id: String,
    pub serial: i64,
    pub name: String,
    pub content: String,
}

/// Where customers' programs look. It is built into them.
pub fn address(place: &Place) -> Option<String> {
    match place {
        Place::Nowhere => None,
        Place::Folder { address, .. } => Some(address.clone()),
        Place::GitHub {
            repository, branch, ..
        } => Some(format!(
            "https://raw.githubusercontent.com/{repository}/{branch}"
        )),
    }
}

pub(crate) fn check_folder(path: &str) -> Result<String> {
    if !Path::new(path.trim()).is_dir() {
        return Err(invalid("target", "Choose a folder that exists."));
    }
    Ok(path.trim().to_owned())
}

pub(crate) fn check_address(address: &str) -> Result<String> {
    let address = address.trim().trim_end_matches('/');
    if !address.starts_with("https://")
        || address.len() < 12
        || address.contains(['?', '#', '@', ' '])
    {
        return Err(invalid(
            "address",
            "Enter the https address where the files of this folder appear.",
        ));
    }
    Ok(address.to_owned())
}

pub(crate) fn check_github(repository: &str, branch: &str, token: &str) -> Result<Place> {
    let repository = repository
        .trim()
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let safe = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    let parts: Vec<_> = repository.split('/').collect();
    if parts.len() != 2 || !parts.iter().all(|p| safe(p)) {
        return Err(invalid(
            "target",
            "Write the repository as owner/name, for example Lil-peaky72/licences.",
        ));
    }
    let branch = Some(branch.trim())
        .filter(|b| !b.is_empty())
        .unwrap_or("main");
    if !safe(branch) {
        return Err(invalid("branch", "Use the name of a branch, usually main."));
    }
    if token.is_empty() || token.len() > 400 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(invalid("token", "Paste the access token from GitHub."));
    }
    Ok(Place::GitHub {
        repository: repository.to_owned(),
        branch: branch.to_owned(),
        token: token.to_owned(),
    })
}

/// Sends every parcel. Answers with what arrived and the first problem, if any.
pub fn send(place: &Place, parcels: &[Parcel]) -> (Vec<(String, i64)>, Option<VendorError>) {
    send_to(GITHUB, place, parcels)
}

/// `api` is GitHub's address, or a stand-in in tests.
pub fn send_to(
    api: &str,
    place: &Place,
    parcels: &[Parcel],
) -> (Vec<(String, i64)>, Option<VendorError>) {
    let mut done = Vec::new();
    for parcel in parcels {
        let sent = match place {
            Place::Nowhere => return (done, None),
            Place::Folder { path, .. } => write_file(Path::new(path), parcel),
            Place::GitHub {
                repository,
                branch,
                token,
            } => Hub { api, token }.put(repository, branch, parcel),
        };
        match sent {
            Ok(()) => done.push((parcel.customer_id.clone(), parcel.serial)),
            Err(error) => return (done, Some(error)),
        }
    }
    (done, None)
}

fn write_file(folder: &Path, parcel: &Parcel) -> Result<()> {
    let fresh = folder.join(format!("{}.new", parcel.name));
    fs::write(&fresh, &parcel.content)
        .and_then(|()| fs::rename(&fresh, folder.join(&parcel.name)))
        .map_err(|e| VendorError::File(e.to_string()))
}

struct Hub<'a> {
    api: &'a str,
    token: &'a str,
}

impl Hub<'_> {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value)> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.api))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", "business-manager-licences")
            .body(body.map(Value::to_string).unwrap_or_default())
            .map_err(|e| VendorError::File(e.to_string()))?;
        let offline = |_| {
            refused("GitHub cannot be reached now. The approval is saved and can be sent later.")
        };
        let mut answer = agent.run(request).map_err(offline)?;
        let status = answer.status().as_u16();
        let text = answer
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .map_err(offline)?;
        Ok((status, serde_json::from_str(&text).unwrap_or_default()))
    }

    fn put(&self, repository: &str, branch: &str, parcel: &Parcel) -> Result<()> {
        let path = format!("/repos/{repository}/contents/{}", parcel.name);
        // GitHub wants to know which version is being replaced.
        let (status, found) = self.call("GET", &format!("{path}?ref={branch}"), None)?;
        let sha = match status {
            200 => found["sha"].as_str().map(str::to_owned),
            404 => None,
            _ => return Err(explain(status)),
        };
        let mut body = json!({
            "message": "Update",
            "content": STANDARD.encode(&parcel.content),
            "branch": branch,
        });
        if let Some(sha) = sha {
            body["sha"] = sha.into();
        }
        match self.call("PUT", &path, Some(&body))?.0 {
            200 | 201 => Ok(()),
            status => Err(explain(status)),
        }
    }
}

fn explain(status: u16) -> VendorError {
    refused(match status {
        401 => "GitHub does not accept the access token. It may have expired; make a new one.",
        403 => {
            "The access token may not write to this repository. Give it Contents: Read and write."
        }
        404 => "GitHub did not find that repository or branch, or the token has no access to it.",
        409 | 422 => "GitHub refused the change. Check the branch name, then try again.",
        _ => "GitHub had a problem. The approval is saved and can be sent later.",
    })
}
