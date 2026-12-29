//! The vendor's own tool. It issues licences by hand, on the vendor's computer,
//! and never needs the internet or a customer's records.
//!
//! The private key is sealed with a passphrase, read from the terminal or from
//! BM_LICENCE_PASSPHRASE. Keep the key file and its passphrase apart, and keep
//! an offline copy: if they are lost, no licence can be renewed.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::Path;

use business_manager_licensing::{
    Installation, Licence, Limits, Standing, TrustedKeys, key_id, read_request, sign_licence,
    verify_licence,
};
use business_manager_seal::{PassphraseSealed, open_with_passphrase, random, seal_with_passphrase};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "\
licence keygen KEY_FILE
licence public KEY_FILE                     the public key to build into the app
licence issue KEY_FILE REGISTER REQUEST_FILE --edition NAME --starts DATE [--ends DATE] [--grace-days N]
        [--refresh-by DATE] [--branches N] [--computers N] [--users N] [--modules a,b] [--any-computer]
licence renew KEY_FILE REGISTER LICENCE_ID [the same options; what is left out stays as it was]
licence add-computer KEY_FILE REGISTER LICENCE_ID REQUEST_FILE
licence remove-computer KEY_FILE REGISTER LICENCE_ID DEVICE_ID
licence suspend | resume | revoke KEY_FILE REGISTER LICENCE_ID --reason TEXT
licence list REGISTER
licence show KEY_FILE LICENCE_FILE
Every change prints a new signed text to send to the customer.";

const SEAL_CONTEXT: &[u8] = b"business-manager licence signing key";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyFile {
    key_id: String,
    sealed: PassphraseSealed,
}

/// One line of the register: what was issued, when and why.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issued {
    at: String,
    action: String,
    reason: String,
    licence: Licence,
}

fn passphrase() -> Outcome<String> {
    if let Ok(value) = std::env::var("BM_LICENCE_PASSPHRASE") {
        return Ok(value);
    }
    eprint!("Passphrase of the signing key: ");
    io::stderr().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn load_key(path: &str) -> Outcome<SigningKey> {
    let file: KeyFile = serde_json::from_str(&fs::read_to_string(path)?)?;
    let seed = open_with_passphrase(&passphrase()?, &file.sealed, SEAL_CONTEXT)?;
    let seed: [u8; 32] = seed
        .as_slice()
        .try_into()
        .map_err(|_| "the key file is damaged")?;
    Ok(SigningKey::from_bytes(&seed))
}

fn write_new(path: &str, content: &str) -> Outcome<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

fn register(path: &str) -> Outcome<Vec<Issued>> {
    if !Path::new(path).exists() {
        return Ok(Vec::new());
    }
    fs::read_to_string(path)?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

fn latest(entries: &[Issued], id: &str) -> Outcome<Licence> {
    entries
        .iter()
        .filter(|e| e.licence.licence_id == id)
        .max_by_key(|e| e.licence.serial)
        .map(|e| e.licence.clone())
        .ok_or_else(|| format!("no licence {id} in this register").into())
}

fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    business_manager_licensing::day_of(seconds)
}

/// Writes the register before showing the text, so nothing is issued unrecorded.
fn publish(
    key: &SigningKey,
    path: &str,
    action: &str,
    reason: &str,
    mut licence: Licence,
) -> Outcome<()> {
    licence.key_id = key_id(&key.verifying_key().to_bytes());
    licence.issued_on = today();
    licence.check()?;
    let entry = Issued {
        at: licence.issued_on.clone(),
        action: action.to_owned(),
        reason: reason.to_owned(),
        licence,
    };
    let mut file = OpenOptions::new().append(true).create(true).open(path)?;
    writeln!(file, "{}", serde_json::to_string(&entry)?)?;
    file.sync_all()?;
    println!("{}", sign_licence(&entry.licence, key));
    Ok(())
}

/// Splits `--name value` pairs from the rest. `--any-computer` takes no value.
fn options(args: &[String]) -> Outcome<(Vec<&str>, HashMap<&str, &str>)> {
    let (mut plain, mut named) = (Vec::new(), HashMap::new());
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.strip_prefix("--") {
            Some("any-computer") => {
                named.insert("any-computer", "");
            }
            Some(name)
                if [
                    "edition",
                    "starts",
                    "ends",
                    "grace-days",
                    "refresh-by",
                    "branches",
                    "computers",
                    "users",
                    "modules",
                    "reason",
                ]
                .contains(&name) =>
            {
                named.insert(name, rest.next().ok_or(format!("--{name} needs a value"))?);
            }
            Some(name) => return Err(format!("unknown option --{name}").into()),
            None => plain.push(arg.as_str()),
        }
    }
    Ok((plain, named))
}

fn apply(licence: &mut Licence, named: &HashMap<&str, &str>) -> Outcome<()> {
    let number = |name: &str| named.get(name).map(|v| v.parse::<u32>()).transpose();
    if let Some(v) = named.get("edition") {
        licence.edition = (*v).to_owned();
    }
    if let Some(v) = named.get("starts") {
        licence.starts_on = (*v).to_owned();
    }
    if let Some(v) = named.get("ends") {
        licence.ends_on = (*v != "never").then(|| (*v).to_owned());
    }
    if let Some(v) = named.get("refresh-by") {
        licence.refresh_by = (*v != "never").then(|| (*v).to_owned());
    }
    if let Some(v) = number("grace-days")? {
        licence.grace_days = v;
    }
    licence.limits.branches = number("branches")?.or(licence.limits.branches);
    licence.limits.computers = number("computers")?.or(licence.limits.computers);
    licence.limits.users = number("users")?.or(licence.limits.users);
    if let Some(v) = named.get("modules") {
        licence.modules = v
            .split(',')
            .map(|m| m.trim().to_owned())
            .filter(|m| !m.is_empty())
            .collect();
    }
    if named.contains_key("any-computer") {
        licence.installations.clear();
    }
    Ok(())
}

fn installation(
    path: &str,
) -> Outcome<(business_manager_licensing::ActivationRequest, Installation)> {
    let request = read_request(&fs::read_to_string(path)?).map_err(|e| e.to_string())?;
    let installation = Installation {
        device_id: request.device_id.clone(),
        key_id: key_id(&hex::decode(&request.public_key)?),
    };
    Ok((request, installation))
}

fn run(args: &[String]) -> Outcome<()> {
    let (plain, named) = options(args)?;
    let reason = named.get("reason").copied().unwrap_or_default();
    match plain.as_slice() {
        ["keygen", file] => {
            let secret = passphrase()?;
            if secret.chars().count() < 16 {
                return Err("choose a passphrase of at least 16 characters".into());
            }
            let seed = random::<32>()?;
            let id = key_id(&SigningKey::from_bytes(&seed).verifying_key().to_bytes());
            let content = KeyFile {
                key_id: id.clone(),
                sealed: seal_with_passphrase(&secret, &seed, SEAL_CONTEXT)?,
            };
            write_new(file, &serde_json::to_string_pretty(&content)?)?;
            println!("Key {id} written. Keep a copy offline, apart from its passphrase.");
        }
        ["public", file] => {
            let public = load_key(file)?.verifying_key().to_bytes();
            println!(
                "{{\"keys\":[{{\"id\":\"{}\",\"publicKey\":\"{}\"}}]}}",
                key_id(&public),
                hex::encode(public)
            );
        }
        ["issue", key, path, request] => {
            let (request, computer) = installation(request)?;
            let mut licence = Licence {
                licence_id: format!("BM-{}", hex::encode(random::<5>()?).to_uppercase()),
                serial: 1,
                key_id: String::new(),
                business_id: request.business_id,
                business_name: request.business_name,
                edition: String::new(),
                modules: Vec::new(),
                limits: Limits::default(),
                installations: vec![computer],
                standing: Standing::Active,
                issued_on: String::new(),
                starts_on: String::new(),
                ends_on: None,
                refresh_by: None,
                grace_days: 0,
            };
            apply(&mut licence, &named)?;
            if register(path)?.iter().any(|e| {
                e.licence.business_id == licence.business_id
                    && e.licence.standing != Standing::Revoked
            }) {
                return Err("this business already has a licence in the register; renew it, or add the computer to it".into());
            }
            publish(&load_key(key)?, path, "issue", reason, licence)?;
        }
        [
            action @ ("renew" | "suspend" | "resume" | "revoke"),
            key,
            path,
            id,
        ] => {
            let mut licence = latest(&register(path)?, id)?;
            if licence.standing == Standing::Revoked {
                return Err("a revoked licence stays revoked; issue a new one".into());
            }
            if *action != "renew" && reason.is_empty() {
                return Err("give --reason".into());
            }
            licence.serial += 1;
            match *action {
                "suspend" => licence.standing = Standing::Suspended,
                "resume" => licence.standing = Standing::Active,
                "revoke" => licence.standing = Standing::Revoked,
                _ => apply(&mut licence, &named)?,
            }
            publish(&load_key(key)?, path, action, reason, licence)?;
        }
        ["add-computer", key, path, id, request] => {
            let mut licence = latest(&register(path)?, id)?;
            let (request, computer) = installation(request)?;
            if request.business_id != licence.business_id {
                return Err("that request comes from a different business".into());
            }
            licence.serial += 1;
            licence
                .installations
                .retain(|i| i.device_id != computer.device_id);
            licence.installations.push(computer);
            if licence
                .limits
                .computers
                .is_some_and(|max| licence.installations.len() > max as usize)
            {
                return Err(
                    "the licence allows no more computers; remove one or raise the limit first"
                        .into(),
                );
            }
            publish(&load_key(key)?, path, "add-computer", reason, licence)?;
        }
        ["remove-computer", key, path, id, device] => {
            let mut licence = latest(&register(path)?, id)?;
            let before = licence.installations.len();
            licence.installations.retain(|i| i.device_id != *device);
            if licence.installations.len() == before {
                return Err("the licence does not name that computer".into());
            }
            if licence.installations.is_empty() {
                return Err(
                    "the last computer cannot be removed; revoke the licence instead".into(),
                );
            }
            licence.serial += 1;
            publish(&load_key(key)?, path, "remove-computer", reason, licence)?;
        }
        ["list", path] => {
            for entry in register(path)? {
                let l = entry.licence;
                println!(
                    "{}  {:<15} {} #{}  {}  {:?}  to {}  {}",
                    entry.at,
                    entry.action,
                    l.licence_id,
                    l.serial,
                    l.business_name,
                    l.standing,
                    l.ends_on.as_deref().unwrap_or("no end"),
                    entry.reason
                );
            }
        }
        ["show", key, file] => {
            let public = load_key(key)?.verifying_key().to_bytes();
            let trusted = TrustedKeys::from_json(&format!(
                "{{\"keys\":[{{\"id\":\"{}\",\"publicKey\":\"{}\"}}]}}",
                key_id(&public),
                hex::encode(public)
            ))
            .map_err(|e| e.to_string())?;
            let licence =
                verify_licence(&fs::read_to_string(file)?, &trusted).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&licence)?);
        }
        _ => println!("{HELP}"),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
