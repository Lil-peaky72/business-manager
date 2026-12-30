//! The developer's side of licensing.
//!
//! Everything lives in one encrypted file on the developer's computer: the
//! signing key, the customers and every approval ever given. The username and
//! password open it. It holds what a customer's request says (business name and
//! computer) and nothing about what the business does.

pub mod publish;
mod store;

use business_manager_licensing::{
    ActivationRequest, Installation, Licence, Limits, Standing, TrustedKeys, date, day_of, days,
    key_id, parcel, read_request, sign_licence, state_on,
};
use business_manager_seal::random;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

pub use store::Vault;

#[derive(Debug, thiserror::Error)]
pub enum VendorError {
    #[error("The username or password is not right.")]
    WrongPassword,
    #[error("That is not the recovery code. Check each group.")]
    WrongCode,
    /// `field` names the box on the screen.
    #[error("{message}")]
    Invalid {
        field: &'static str,
        message: String,
    },
    #[error("{0}")]
    Refused(String),
    #[error("The licence file could not be read or written: {0}")]
    File(String),
}

pub type Result<T> = std::result::Result<T, VendorError>;

fn invalid(field: &'static str, message: impl Into<String>) -> VendorError {
    VendorError::Invalid {
        field,
        message: message.into(),
    }
}
fn refused(message: &str) -> VendorError {
    VendorError::Refused(message.to_owned())
}

/// What a customer may use, and for how long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Terms {
    pub edition: String,
    pub starts_on: String,
    /// The last paid day. `None` for a licence without an end.
    pub ends_on: Option<String>,
    /// Days the program stays open after that.
    pub grace_days: u32,
    pub branches: Option<u32>,
    pub computers: Option<u32>,
    pub users: Option<u32>,
    /// The customer's program must reach the internet at least this often, so
    /// that a pause arrives. `None`: never asked for.
    #[serde(default)]
    pub online_every_days: Option<u32>,
    /// Shown to the customer.
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contact {
    pub phone: String,
    pub email: String,
    /// Only for the developer, such as what was paid.
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Computer {
    device_id: String,
    key_id: String,
    app_version: String,
    added_on: String,
}

/// One approval or change: never edited afterwards.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issued {
    on: String,
    action: String,
    reason: String,
    licence: Licence,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Customer {
    contact: Contact,
    computers: Vec<Computer>,
    /// Never empty; the last one counts.
    issued: Vec<Issued>,
    /// The serial that customers can fetch now.
    published: i64,
}

impl Customer {
    fn licence(&self) -> &Licence {
        &self
            .issued
            .last()
            .expect("a customer has a licence")
            .licence
    }
}

/// Where approvals are put so that customers' programs find them by themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Place {
    /// Only by sending the text.
    #[default]
    Nowhere,
    /// A folder that something else puts online.
    Folder { path: String, address: String },
    /// A public GitHub repository, which costs nothing. The token may only write there.
    GitHub {
        repository: String,
        branch: String,
        token: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    /// Shown to customers, so they know whom to ask.
    contact: String,
    #[serde(default)]
    phone: String,
    trial_days: Option<u32>,
    place: Place,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Register {
    seed: String,
    settings: Settings,
    customers: Vec<Customer>,
}

impl zeroize::Zeroize for Register {
    fn zeroize(&mut self) {
        self.seed.zeroize();
        if let Place::GitHub { token, .. } = &mut self.settings.place {
            token.zeroize();
        }
    }
}

// What the screens receive ---------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerView {
    pub id: String,
    pub business_name: String,
    pub contact: Contact,
    /// `active`, `ending` (last month), `grace`, `ended`, `notStarted`, `paused` or `withdrawn`.
    pub state: &'static str,
    pub terms: Terms,
    /// The last day the customer's program is open.
    pub closes_on: Option<String>,
    pub days_left: Option<i64>,
    pub computers: Vec<ComputerView>,
    pub history: Vec<HistoryView>,
    /// The newest approval is online for the customer's program to fetch.
    pub published: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerView {
    pub device_id: String,
    pub app_version: String,
    pub added_on: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub on: String,
    pub action: String,
    pub reason: String,
    pub ends_on: Option<String>,
}

/// What a pasted request says, before anything is approved.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestView {
    pub business_name: String,
    pub device_id: String,
    pub app_version: String,
    /// The licence this business already has.
    pub customer_id: Option<String>,
    /// That licence already covers this computer.
    pub known_computer: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub username: String,
    pub contact: String,
    /// For calls and WhatsApp, shown to customers.
    pub phone: String,
    pub trial_days: Option<u32>,
    /// `nowhere`, `folder` or `gitHub`.
    pub place: &'static str,
    /// The folder or the repository.
    pub target: String,
    pub branch: String,
    /// A token is stored. It is never shown again.
    pub has_token: bool,
    pub address: Option<String>,
    /// The text to build into the customers' program. It holds no secret.
    pub build_text: String,
    pub waiting: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsInput {
    pub contact: String,
    pub phone: String,
    pub trial_days: Option<u32>,
    pub place: String,
    pub target: String,
    pub branch: String,
    /// For a folder: where its files appear on the internet.
    pub address: String,
    /// `None` keeps the stored one.
    pub token: Option<String>,
}

fn today() -> String {
    day_of(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

fn plain(field: &'static str, value: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(invalid(
            field,
            format!("Keep this under {max} characters, on one line."),
        ));
    }
    Ok(value.to_owned())
}

fn computer_of(request: &ActivationRequest) -> Result<Computer> {
    let key = hex::decode(&request.public_key).map_err(|_| unreadable())?;
    Ok(Computer {
        device_id: request.device_id.clone(),
        key_id: key_id(&key),
        app_version: request.app_version.clone(),
        added_on: today(),
    })
}
fn unreadable() -> VendorError {
    invalid(
        "request",
        "This is not a complete licence request. Ask the customer to copy the whole text again.",
    )
}
fn parse(text: &str) -> Result<ActivationRequest> {
    let request = read_request(text).map_err(|_| unreadable())?;
    let short = |value: &str, max| !value.trim().is_empty() && value.chars().count() <= max;
    if !short(&request.business_id, 64)
        || !short(&request.business_name, 160)
        || !short(&request.device_id, 64)
        || !short(&request.app_version, 40)
    {
        return Err(unreadable());
    }
    Ok(request)
}

fn apply(licence: &mut Licence, terms: &Terms) -> Result<()> {
    licence.edition = plain("edition", &terms.edition, 40)?;
    licence.starts_on = terms.starts_on.trim().to_owned();
    licence.ends_on = terms
        .ends_on
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    licence.grace_days = terms.grace_days;
    licence.limits = Limits {
        branches: terms.branches,
        computers: terms.computers,
        users: terms.users,
    };
    licence.online_every_days = terms.online_every_days;
    licence.message = plain("message", &terms.message, 300)?;
    if terms
        .online_every_days
        .is_some_and(|n| !(1..=366).contains(&n))
    {
        return Err(invalid("onlineEveryDays", "Choose 1 to 366 days."));
    }
    if terms.grace_days > 366 {
        return Err(invalid("graceDays", "Allow at most 366 days."));
    }
    let names = [
        ("branches", terms.branches),
        ("computers", terms.computers),
        ("users", terms.users),
    ];
    if let Some((field, _)) = names.iter().find(|(_, limit)| *limit == Some(0)) {
        return Err(invalid(field, "Allow at least one, or leave it empty."));
    }
    if days(&licence.starts_on).is_none() {
        return Err(invalid("startsOn", "Choose the first day."));
    }
    if let Some(end) = &licence.ends_on
        && (days(end).is_none() || *end < licence.starts_on)
    {
        return Err(invalid("endsOn", "Choose a last day after the first."));
    }
    if licence.edition.is_empty() {
        return Err(invalid(
            "edition",
            "Name the edition, for example Standard.",
        ));
    }
    Ok(())
}

fn view(customer: &Customer) -> CustomerView {
    let licence = customer.licence();
    let now = today();
    let closes_on = licence.closes_on();
    let days_left = closes_on
        .as_deref()
        .and_then(days)
        .zip(days(&now))
        .map(|(end, now)| end - now);
    let anywhere = Licence {
        installations: Vec::new(),
        ..licence.clone()
    };
    use business_manager_licensing::State;
    let state = match state_on(&anywhere, &now, "", "").0 {
        State::Suspended => "paused",
        State::Revoked => "withdrawn",
        State::Expired => "ended",
        State::Grace => "grace",
        State::NotStarted => "notStarted",
        _ if days_left.is_some_and(|left| left <= 30) => "ending",
        _ => "active",
    };
    CustomerView {
        id: licence.licence_id.clone(),
        business_name: licence.business_name.clone(),
        contact: customer.contact.clone(),
        state,
        terms: Terms {
            edition: licence.edition.clone(),
            starts_on: licence.starts_on.clone(),
            ends_on: licence.ends_on.clone(),
            grace_days: licence.grace_days,
            branches: licence.limits.branches,
            computers: licence.limits.computers,
            users: licence.limits.users,
            online_every_days: licence.online_every_days,
            message: licence.message.clone(),
        },
        closes_on,
        days_left,
        computers: customer
            .computers
            .iter()
            .map(|c| ComputerView {
                device_id: c.device_id.clone(),
                app_version: c.app_version.clone(),
                added_on: c.added_on.clone(),
            })
            .collect(),
        history: customer
            .issued
            .iter()
            .rev()
            .map(|i| HistoryView {
                on: i.on.clone(),
                action: i.action.clone(),
                reason: i.reason.clone(),
                ends_on: i.licence.ends_on.clone(),
            })
            .collect(),
        published: customer.published == licence.serial,
    }
}

/// What the developer decides about a customer who has a licence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    Pause,
    Resume,
    Withdraw,
}

impl Vault {
    fn key(&self) -> Result<SigningKey> {
        let seed: [u8; 32] = hex::decode(&self.register.seed)
            .ok()
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| VendorError::File("the signing key is damaged".to_owned()))?;
        Ok(SigningKey::from_bytes(&seed))
    }

    /// The customers' program, as built from this vault's settings, trusts this.
    pub fn trusted(&self) -> Result<TrustedKeys> {
        TrustedKeys::from_json(&self.build_text()?).map_err(|e| VendorError::File(e.to_string()))
    }

    fn build_text(&self) -> Result<String> {
        let public = self.key()?.verifying_key().to_bytes();
        let settings = &self.register.settings;
        let contact = Some(&settings.contact).filter(|c| !c.is_empty());
        let phone = Some(&settings.phone).filter(|p| !p.is_empty());
        Ok(serde_json::json!({
            "keys": [{"id": key_id(&public), "publicKey": hex::encode(public)}],
            "address": publish::address(&settings.place),
            "contact": contact,
            "phone": phone,
            "trialDays": settings.trial_days,
        })
        .to_string())
    }

    pub fn customers(&self) -> Vec<CustomerView> {
        let mut all: Vec<_> = self.register.customers.iter().map(view).collect();
        // Who needs attention first, then by name.
        all.sort_by_key(|c| {
            let rank = match c.state {
                "ended" | "grace" => 0,
                "ending" => 1,
                "active" | "notStarted" => 2,
                "paused" => 3,
                _ => 4,
            };
            (
                rank,
                if rank < 2 {
                    c.days_left.unwrap_or(0)
                } else {
                    0
                },
                c.business_name.to_lowercase(),
            )
        });
        all
    }

    fn position(&self, id: &str) -> Result<usize> {
        self.register
            .customers
            .iter()
            .position(|c| c.licence().licence_id == id)
            .ok_or_else(|| refused("That customer was not found."))
    }

    pub fn customer(&self, id: &str) -> Result<CustomerView> {
        Ok(view(&self.register.customers[self.position(id)?]))
    }

    fn current_for(&self, business_id: &str) -> Option<&Customer> {
        self.register.customers.iter().find(|c| {
            c.licence().business_id == business_id && c.licence().standing != Standing::Revoked
        })
    }

    pub fn read_request(&self, text: &str) -> Result<RequestView> {
        let request = parse(text)?;
        let computer = computer_of(&request)?;
        let customer = self.current_for(&request.business_id);
        Ok(RequestView {
            customer_id: customer.map(|c| c.licence().licence_id.clone()),
            known_computer: customer.is_some_and(|c| {
                c.computers
                    .iter()
                    .any(|k| k.device_id == computer.device_id && k.key_id == computer.key_id)
            }),
            business_name: request.business_name,
            device_id: request.device_id,
            app_version: request.app_version,
        })
    }

    /// Approves a new customer.
    pub fn approve(
        &mut self,
        text: &str,
        terms: &Terms,
        contact: &Contact,
    ) -> Result<CustomerView> {
        self.reachable(terms)?;
        let request = parse(text)?;
        if self.current_for(&request.business_id).is_some() {
            return Err(refused(
                "This business already has a licence. Open it to renew it or to add this computer.",
            ));
        }
        let computer = computer_of(&request)?;
        let id = format!(
            "BM-{}",
            hex::encode(random::<5>().map_err(|e| VendorError::File(e.to_string()))?)
                .to_uppercase()
        );
        let mut licence = Licence {
            licence_id: id.clone(),
            serial: 0,
            key_id: String::new(),
            business_id: request.business_id,
            business_name: request.business_name,
            edition: String::new(),
            modules: Vec::new(),
            limits: Limits::default(),
            installations: Vec::new(),
            standing: Standing::Active,
            issued_on: String::new(),
            starts_on: String::new(),
            ends_on: None,
            refresh_by: None,
            online_every_days: None,
            grace_days: 0,
            message: String::new(),
        };
        apply(&mut licence, terms)?;
        let mut customer = Customer {
            contact: clean_contact(contact)?,
            computers: vec![computer],
            issued: Vec::new(),
            published: 0,
        };
        self.sign(&mut customer, licence, "Approved", "")?;
        self.register.customers.push(customer);
        self.save().inspect_err(|_| {
            self.register.customers.pop();
        })?;
        self.customer(&id)
    }

    /// Completes and records a licence: the next number, today, and the computers.
    fn sign(
        &self,
        customer: &mut Customer,
        mut licence: Licence,
        action: &str,
        reason: &str,
    ) -> Result<()> {
        licence.serial += 1;
        licence.key_id = key_id(&self.key()?.verifying_key().to_bytes());
        licence.issued_on = today();
        licence.installations = customer
            .computers
            .iter()
            .map(|c| Installation {
                device_id: c.device_id.clone(),
                key_id: c.key_id.clone(),
            })
            .collect();
        licence.check().map_err(refused)?;
        customer.issued.push(Issued {
            on: licence.issued_on.clone(),
            action: action.to_owned(),
            reason: plain("reason", reason, 240)?,
            licence,
        });
        Ok(())
    }

    /// Changes one customer and records why. Nothing is kept if it fails.
    fn change(
        &mut self,
        id: &str,
        action: &str,
        reason: &str,
        work: impl FnOnce(&mut Customer, &mut Licence) -> Result<()>,
    ) -> Result<CustomerView> {
        let at = self.position(id)?;
        let mut customer = self.register.customers[at].clone();
        let mut licence = customer.licence().clone();
        if licence.standing == Standing::Revoked {
            return Err(refused(
                "A withdrawn licence stays withdrawn. Approve a new request from this customer.",
            ));
        }
        work(&mut customer, &mut licence)?;
        self.sign(&mut customer, licence, action, reason)?;
        let before = std::mem::replace(&mut self.register.customers[at], customer);
        if let Err(error) = self.save() {
            self.register.customers[at] = before;
            return Err(error);
        }
        self.customer(id)
    }

    /// A customer can only be asked to go online for something that is there.
    fn reachable(&self, terms: &Terms) -> Result<()> {
        if terms.online_every_days.is_some() && self.register.settings.place == Place::Nowhere {
            return Err(invalid(
                "onlineEveryDays",
                "Set up online approvals under Settings first.",
            ));
        }
        Ok(())
    }

    /// Renews, or changes what the customer may use.
    pub fn renew(&mut self, id: &str, terms: &Terms, reason: &str) -> Result<CustomerView> {
        self.reachable(terms)?;
        let now = self.customer(id)?.terms.ends_on;
        let longer = now.is_some() && (terms.ends_on.is_none() || terms.ends_on > now);
        let action = if longer { "Renewed" } else { "Changed" };
        self.change(id, action, reason, |customer, licence| {
            apply(licence, terms)?;
            fits(customer, licence)
        })
    }

    pub fn decide(
        &mut self,
        id: &str,
        decision: Decision,
        reason: &str,
        message: &str,
    ) -> Result<CustomerView> {
        if reason.trim().is_empty() && decision != Decision::Resume {
            return Err(invalid("reason", "Say why. Only you see this."));
        }
        let (action, standing) = match decision {
            Decision::Pause => ("Paused", Standing::Suspended),
            Decision::Resume => ("Resumed", Standing::Active),
            Decision::Withdraw => ("Withdrawn", Standing::Revoked),
        };
        self.change(id, action, reason, |_, licence| {
            if licence.standing == standing {
                return Err(refused("That is already so."));
            }
            licence.standing = standing;
            licence.message = plain("message", message, 300)?;
            Ok(())
        })
    }

    pub fn add_computer(&mut self, id: &str, text: &str) -> Result<CustomerView> {
        let request = parse(text)?;
        let computer = computer_of(&request)?;
        self.change(id, "Computer added", "", |customer, licence| {
            if request.business_id != licence.business_id {
                return Err(invalid(
                    "request",
                    "This request comes from a different business.",
                ));
            }
            // The same computer with a new key was set up again.
            customer
                .computers
                .retain(|c| c.device_id != computer.device_id);
            customer.computers.push(computer);
            licence.business_name = request.business_name.clone();
            fits(customer, licence)
        })
    }

    pub fn remove_computer(
        &mut self,
        id: &str,
        device_id: &str,
        reason: &str,
    ) -> Result<CustomerView> {
        self.change(id, "Computer removed", reason, |customer, _| {
            customer.computers.retain(|c| c.device_id != device_id);
            if customer.computers.is_empty() {
                return Err(refused(
                    "The last computer cannot be removed. Pause or withdraw the licence instead.",
                ));
            }
            Ok(())
        })
    }

    pub fn set_contact(&mut self, id: &str, contact: &Contact) -> Result<CustomerView> {
        let at = self.position(id)?;
        let contact = clean_contact(contact)?;
        self.register.customers[at].contact = contact;
        self.save()?;
        self.customer(id)
    }

    /// The signed text to send by hand. It is worth nothing to anyone else.
    pub fn licence_text(&self, id: &str) -> Result<String> {
        let customer = &self.register.customers[self.position(id)?];
        Ok(sign_licence(customer.licence(), &self.key()?))
    }

    pub fn settings(&self) -> Result<SettingsView> {
        let settings = &self.register.settings;
        let (place, target, branch, has_token) = match &settings.place {
            Place::Nowhere => ("nowhere", "", "", false),
            Place::Folder { path, .. } => ("folder", path.as_str(), "", false),
            Place::GitHub {
                repository,
                branch,
                token,
            } => (
                "gitHub",
                repository.as_str(),
                branch.as_str(),
                !token.is_empty(),
            ),
        };
        Ok(SettingsView {
            username: self.username().to_owned(),
            contact: settings.contact.clone(),
            phone: settings.phone.clone(),
            trial_days: settings.trial_days,
            place,
            target: target.to_owned(),
            branch: branch.to_owned(),
            has_token,
            address: publish::address(&settings.place),
            build_text: self.build_text()?,
            waiting: self.waiting().len(),
        })
    }

    pub fn save_settings(&mut self, input: &SettingsInput) -> Result<SettingsView> {
        let place = match input.place.as_str() {
            "nowhere" => Place::Nowhere,
            "folder" => Place::Folder {
                path: publish::check_folder(&input.target)?,
                address: publish::check_address(&input.address)?,
            },
            "gitHub" => {
                let kept = match &self.register.settings.place {
                    Place::GitHub { token, .. } => token.clone(),
                    _ => String::new(),
                };
                publish::check_github(
                    &input.target,
                    &input.branch,
                    input.token.clone().unwrap_or(kept).trim(),
                )?
            }
            _ => return Err(invalid("place", "Choose where approvals go.")),
        };
        if input.trial_days.is_some_and(|n| !(1..=366).contains(&n)) {
            return Err(invalid(
                "trialDays",
                "Choose 1 to 366 days, or leave it empty.",
            ));
        }
        let asked = self
            .register
            .customers
            .iter()
            .map(Customer::licence)
            .filter(|l| l.online_every_days.is_some() && l.standing != Standing::Revoked)
            .count();
        if place == Place::Nowhere && asked > 0 {
            return Err(invalid(
                "place",
                "Some customers must go online regularly, and would be closed. Change that for them first, under Renew or change.",
            ));
        }
        let moved = publish::address(&place) != publish::address(&self.register.settings.place);
        self.register.settings = Settings {
            contact: plain("contact", &input.contact, 160)?,
            phone: whole_number(&input.phone)?,
            trial_days: input.trial_days,
            place,
        };
        if moved {
            for customer in &mut self.register.customers {
                customer.published = 0;
            }
        }
        self.save()?;
        self.settings()
    }

    /// Approvals that customers cannot fetch yet.
    fn waiting(&self) -> Vec<usize> {
        if self.register.settings.place == Place::Nowhere {
            return Vec::new();
        }
        (0..self.register.customers.len())
            .filter(|&at| {
                let customer = &self.register.customers[at];
                customer.published != customer.licence().serial
            })
            .collect()
    }

    /// What to put online now. Take it, publish it without holding the vault,
    /// then report back with [`Vault::mark_published`].
    pub fn outgoing(&self) -> Result<(Place, Vec<publish::Parcel>)> {
        let key = self.key()?;
        let parcels = self
            .waiting()
            .into_iter()
            .map(|at| {
                let licence = self.register.customers[at].licence();
                Ok(publish::Parcel {
                    customer_id: licence.licence_id.clone(),
                    serial: licence.serial,
                    name: parcel::name(&licence.business_id),
                    content: parcel::write(&licence.business_id, &sign_licence(licence, &key))
                        .map_err(|e| VendorError::File(e.to_string()))?,
                })
            })
            .collect::<Result<_>>()?;
        Ok((self.register.settings.place.clone(), parcels))
    }

    pub fn mark_published(&mut self, done: &[(String, i64)]) -> Result<()> {
        for customer in &mut self.register.customers {
            let id = &customer.licence().licence_id;
            if let Some((_, serial)) = done.iter().find(|(done, _)| done == id) {
                customer.published = *serial;
            }
        }
        if done.is_empty() { Ok(()) } else { self.save() }
    }
}

fn fits(customer: &Customer, licence: &Licence) -> Result<()> {
    match licence.limits.computers {
        Some(most) if customer.computers.len() > most as usize => Err(invalid(
            "computers",
            format!(
                "This customer would have {} computers. Raise the limit, or remove one first.",
                customer.computers.len()
            ),
        )),
        _ => Ok(()),
    }
}

/// The number as customers' phones need it, or nothing.
fn whole_number(phone: &str) -> Result<String> {
    let number: String = phone.chars().filter(|c| !" -()".contains(*c)).collect();
    let digits = number.strip_prefix('+').unwrap_or_default();
    if number.is_empty()
        || ((8..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
    {
        return Ok(number);
    }
    Err(invalid(
        "phone",
        "Write the whole number, for example +255712345678.",
    ))
}

fn clean_contact(contact: &Contact) -> Result<Contact> {
    Ok(Contact {
        phone: plain("phone", &contact.phone, 40)?,
        email: plain("email", &contact.email, 254)?,
        note: plain("note", &contact.note, 500)?,
    })
}

/// A date some whole months after another, for the usual lengths of a licence.
/// The last day is the day before, so a year from 1 January ends on 31 December.
pub fn months_after(start: &str, months: u32) -> Option<String> {
    days(start)?;
    let mut parts = start.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let index = year * 12 + month - 1 + i64::from(months);
    let first = format!(
        "{:04}-{:02}-01",
        index.div_euclid(12),
        index.rem_euclid(12) + 1
    );
    let next = index + 1;
    let after = format!(
        "{:04}-{:02}-01",
        next.div_euclid(12),
        next.rem_euclid(12) + 1
    );
    let length = days(&after)? - days(&first)?;
    Some(date(days(&first)? + (day - 1).min(length) - 1))
}

#[cfg(test)]
mod tests {
    use super::months_after;

    #[test]
    fn a_licence_ends_the_day_before_the_same_date() {
        let after = |start, months| months_after(start, months).unwrap();
        assert_eq!(after("2027-01-01", 12), "2027-12-31");
        assert_eq!(after("2026-12-30", 1), "2027-01-29");
        assert_eq!(after("2027-01-31", 1), "2027-02-28");
        assert_eq!(after("2027-03-15", 6), "2027-09-14");
        assert_eq!(months_after("soon", 1), None);
    }
}
