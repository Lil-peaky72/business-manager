//! Identity: registration, staff accounts, sign-in and sessions.
//! Everything is local; nothing here uses the network.

mod error;
pub mod password;
pub mod staff;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bm_core::actor::{Actor, ActorError, ActorProvider};
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub use error::IdentityError;

/// Proposed values; the owner has not approved session or lockout limits.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
pub const ABSOLUTE_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);
pub const FREE_ATTEMPTS: i64 = 5;
pub const BASE_LOCK_SECONDS: i64 = 30;
pub const MAX_LOCK_SECONDS: i64 = 15 * 60;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// Access to the one open database. Hold the lock only inside `operation`.
pub trait Store: Send + Sync {
    fn with_database<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, IdentityError>,
    ) -> Result<T, IdentityError>;
}

impl Store for Mutex<Database> {
    fn with_database<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, IdentityError>,
    ) -> Result<T, IdentityError> {
        operation(&mut lock(self))
    }
}

impl<S: Store> Store for std::sync::Arc<S> {
    fn with_database<T>(
        &self,
        operation: impl FnOnce(&mut Database) -> Result<T, IdentityError>,
    ) -> Result<T, IdentityError> {
        (**self).with_database(operation)
    }
}

pub trait Clock: Send + Sync {
    fn wall(&self) -> SystemTime;
    fn monotonic(&self) -> Instant;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
    fn monotonic(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub business_name: String,
    pub owner_name: String,
    pub login: String,
    pub password: Secret,
}

/// A password in transit: wiped on drop and never printed.
#[derive(Deserialize)]
#[serde(from = "String")]
pub struct Secret(Zeroizing<String>);

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Secret(Zeroizing::new(value))
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessProfile {
    pub id: String,
    pub name: String,
    /// Fixed at registration: later records will be denominated in it.
    pub currency: String,
    pub time_zone: String,
    pub locale: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileUpdate {
    pub name: String,
    pub time_zone: String,
    pub locale: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub user_id: String,
    pub display_name: String,
    pub is_owner: bool,
    /// The owner, or the branch manager who looks after this computer.
    pub in_charge: bool,
    /// Nothing works until a password chosen by someone else is replaced.
    pub must_change_password: bool,
}

struct Session {
    business_id: String,
    user_id: String,
    session_id: String,
    epoch: i64,
    started: (Instant, SystemTime),
    active: (Instant, SystemTime),
}

pub struct Identity<S: Store, C: Clock = SystemClock> {
    store: S,
    clock: C,
    /// The single signed-in user of this desktop process. Never persisted.
    session: Mutex<Option<Session>>,
    /// Serialises sign-in and sign-out, so guesses cannot run in parallel.
    gate: Mutex<()>,
    /// Verified for unknown logins so they cost the same as real ones.
    decoy: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn new_id() -> Result<String, IdentityError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| IdentityError::Internal)?;
    Ok(hex::encode(bytes))
}

fn text(value: &str, field: &'static str, max: usize) -> Result<String, IdentityError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(IdentityError::Invalid(field));
    }
    Ok(value.to_owned())
}

/// ASCII only and case-insensitive, so look-alike logins cannot coexist.
fn normalise_login(login: &str) -> Result<String, IdentityError> {
    let login = login.trim().to_ascii_lowercase();
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._-@".contains(c);
    if !(3..=64).contains(&login.len()) || !login.chars().all(allowed) {
        return Err(IdentityError::Invalid("login"));
    }
    Ok(login)
}

fn shaped(value: &str, field: &'static str, extra: &str) -> Result<String, IdentityError> {
    let value = text(value, field, 64)?;
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    {
        return Err(IdentityError::Invalid(field));
    }
    Ok(value)
}

/// Either clock running out ends the session: the monotonic clock may pause
/// during sleep, and the wall clock can be turned back.
fn expired(since: (Instant, SystemTime), now: (Instant, SystemTime), limit: Duration) -> bool {
    now.0.saturating_duration_since(since.0) >= limit
        || now
            .1
            .duration_since(since.1)
            .is_ok_and(|gone| gone >= limit)
}

struct Candidate {
    business_id: String,
    user_id: String,
    display_name: String,
    is_owner: bool,
    in_charge: bool,
    must_change: bool,
    hash: String,
    epoch: i64,
    failures: i64,
    locked_until: i64,
}

impl<S: Store> Identity<S, SystemClock> {
    pub fn new(store: S) -> Result<Self, IdentityError> {
        Self::with_clock(store, SystemClock)
    }
}

impl<S: Store, C: Clock> Identity<S, C> {
    pub fn with_clock(store: S, clock: C) -> Result<Self, IdentityError> {
        Ok(Self {
            store,
            clock,
            session: Mutex::new(None),
            gate: Mutex::new(()),
            decoy: password::hash(&new_id()?)?,
        })
    }

    fn now(&self) -> (Instant, SystemTime) {
        (self.clock.monotonic(), self.clock.wall())
    }

    fn unix(&self) -> i64 {
        self.clock
            .wall()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }

    pub fn is_registered(&self) -> Result<bool, IdentityError> {
        self.store.with_database(|db| {
            Ok(db
                .read(|c| c.query_row("SELECT EXISTS(SELECT 1 FROM business)", [], |r| r.get(0)))?)
        })
    }

    /// Creates the business and its first owner atomically. Possible only once.
    /// It does not sign the owner in.
    pub fn register(&self, input: Registration) -> Result<(), IdentityError> {
        let business = text(&input.business_name, "businessName", 160)?;
        let owner = text(&input.owner_name, "ownerName", 160)?;
        let login = normalise_login(&input.login)?;
        password::check_policy(&input.password.0)?;
        if self.is_registered()? {
            return Err(IdentityError::AlreadyRegistered);
        }
        let hash = password::hash(&input.password.0)?;
        let (business_id, user_id, role_id) = (new_id()?, new_id()?, new_id()?);
        let default_role_ids = [new_id()?, new_id()?, new_id()?, new_id()?];
        let (assignment_id, branch_id, device_id) = (new_id()?, new_id()?, new_id()?);

        self.store.with_database(|db| {
            db.transaction(|tx| {
                // Re-checked under BEGIN IMMEDIATE: this is the authoritative test.
                let taken: bool =
                    tx.query_row("SELECT EXISTS(SELECT 1 FROM business)", [], |r| r.get(0))?;
                if taken {
                    return Err(IdentityError::AlreadyRegistered);
                }
                tx.execute(
                    &format!(
                        "INSERT INTO business (id, name, created_at, updated_at)
                         VALUES (?1, ?2, {NOW}, {NOW})"
                    ),
                    params![business_id, business],
                )?;
                tx.execute(
                    &format!(
                        "INSERT INTO branch (id, business_id, code, name, created_at, updated_at)
                         VALUES (?1, ?2, 'MAIN', 'Main', {NOW}, {NOW})"
                    ),
                    params![branch_id, business_id],
                )?;
                tx.execute(
                    &format!(
                        "INSERT INTO device (id, business_id, branch_id, kind, number_prefix, created_at, updated_at)
                         VALUES (?1, ?2, ?3, 'hub', 'MAIN', {NOW}, {NOW})"
                    ),
                    params![device_id, business_id, branch_id],
                )?;
                tx.execute(
                    &format!(
                        "INSERT INTO app_user
                           (id, business_id, login, display_name, password_hash, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, {NOW}, {NOW})"
                    ),
                    params![user_id, business_id, login, owner, hash],
                )?;
                tx.execute(
                    &format!(
                        "INSERT INTO role (id, business_id, name, is_system, created_at)
                         VALUES (?1, ?2, 'Owner', 1, {NOW})"
                    ),
                    params![role_id, business_id],
                )?;
                // Seed the common wholesale staff roles so setup starts with
                // useful choices. Their permissions remain owner-configurable.
                for (id, name) in [
                    (&default_role_ids[0], "Store Manager"),
                    (&default_role_ids[1], "Seller"),
                    (&default_role_ids[2], "Cashier"),
                    (&default_role_ids[3], "Inventory Clerk"),
                ] {
                    tx.execute(
                        &format!(
                            "INSERT INTO role (id, business_id, name, is_system, created_at)
                             VALUES (?1, ?2, ?3, 0, {NOW})"
                        ),
                        params![id, business_id, name],
                    )?;
                }
                // Same table the upgrade migration uses, so new and existing
                // businesses start with identical staff permissions.
                tx.execute(
                    "INSERT INTO role_permission (business_id, role_id, permission_code)
                     SELECT r.business_id, r.id, d.permission_code
                     FROM role r JOIN default_role_permission d ON d.role_name = r.name
                     WHERE r.business_id = ?1 AND r.is_system = 0",
                    params![business_id],
                )?;
                tx.execute(
                    &format!(
                        "INSERT INTO user_role (id, business_id, user_id, role_id, created_at)
                         VALUES (?1, ?2, ?3, ?4, {NOW})"
                    ),
                    params![assignment_id, business_id, user_id, role_id],
                )?;
                tx.execute(
                    &format!(
                        "UPDATE business SET owner_user_id = ?1, status = 'active',
                         updated_at = {NOW} WHERE id = ?2"
                    ),
                    params![user_id, business_id],
                )?;
                tx.execute(
                    "INSERT INTO owner_bootstrap (id, business_id, user_id) VALUES (1, ?1, ?2)",
                    params![business_id, user_id],
                )?;
                Ok(())
            })
        })
    }

    /// Signs in the owner or an active employee who has an account.
    pub fn login(&self, login: &str, password: Secret) -> Result<SessionInfo, IdentityError> {
        let _gate = lock(&self.gate);
        *lock(&self.session) = None;
        if !self.is_registered()? {
            return Err(IdentityError::NotRegistered);
        }
        let candidate = match normalise_login(login) {
            Ok(login) if password.0.len() <= password::MAX_PASSWORD_BYTES => self.find(&login)?,
            _ => None,
        };
        let Some(candidate) = candidate else {
            password::verify("decoy", &self.decoy);
            return Err(IdentityError::InvalidCredentials);
        };

        // Clamped so a clock moved backwards cannot lock the owner out for long.
        let wait = (candidate.locked_until - self.unix()).min(MAX_LOCK_SECONDS);
        if wait > 0 {
            return Err(IdentityError::LockedOut {
                retry_after_seconds: wait,
            });
        }

        // Hashing is slow by design, so it runs without the database lock.
        if !password::verify(&password.0, &candidate.hash) {
            self.record_failure(&candidate)?;
            return Err(IdentityError::InvalidCredentials);
        }

        self.store.with_database(|db| {
            db.transaction(|tx| {
                // The account may have changed while the hash was being checked.
                let changed = tx.execute(
                    "UPDATE user_auth SET failed_attempts = 0, locked_until = 0,
                       last_sign_in_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                     WHERE business_id = ?1 AND user_id = ?2 AND auth_epoch = ?3",
                    params![candidate.business_id, candidate.user_id, candidate.epoch],
                )?;
                if changed != 1 {
                    return Err(IdentityError::InvalidCredentials);
                }
                Ok(())
            })
        })?;

        let now = self.now();
        *lock(&self.session) = Some(Session {
            business_id: candidate.business_id,
            user_id: candidate.user_id.clone(),
            session_id: new_id()?,
            epoch: candidate.epoch,
            started: now,
            active: now,
        });
        Ok(SessionInfo {
            user_id: candidate.user_id,
            display_name: candidate.display_name,
            is_owner: candidate.is_owner,
            in_charge: candidate.in_charge,
            must_change_password: candidate.must_change,
        })
    }

    fn find(&self, login: &str) -> Result<Option<Candidate>, IdentityError> {
        self.store.with_database(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT u.business_id, u.id, u.display_name, u.password_hash,
                            a.auth_epoch, a.failed_attempts, a.locked_until,
                            b.owner_user_id IS u.id, a.must_change,
                            b.owner_user_id IS u.id OR EXISTS(SELECT 1 FROM app_meta m WHERE m.key = 'device.in_charge' AND m.value = u.id)
                     FROM app_user u
                     JOIN business b ON b.id = u.business_id
                     JOIN user_auth a ON a.business_id = u.business_id AND a.user_id = u.id
                     WHERE u.login = ?1 AND u.status = 'active' AND b.status = 'active'
                       AND NOT EXISTS (SELECT 1 FROM employee e WHERE e.business_id = u.business_id
                                       AND e.linked_user_id = u.id AND e.status = 'inactive')",
                    [login],
                    |r| {
                        Ok(Candidate {
                            business_id: r.get(0)?,
                            user_id: r.get(1)?,
                            display_name: r.get(2)?,
                            hash: r.get(3)?,
                            epoch: r.get(4)?,
                            failures: r.get(5)?,
                            locked_until: r.get(6)?,
                            is_owner: r.get(7)?,
                            must_change: r.get(8)?,
                            in_charge: r.get(9)?,
                        })
                    },
                )
                .optional()
            })?)
        })
    }

    fn record_failure(&self, candidate: &Candidate) -> Result<(), IdentityError> {
        let failures = candidate.failures.saturating_add(1);
        let locked_until = if failures >= FREE_ATTEMPTS {
            let doublings = (failures - FREE_ATTEMPTS).min(10);
            self.unix() + (BASE_LOCK_SECONDS << doublings).min(MAX_LOCK_SECONDS)
        } else {
            0
        };
        self.store.with_database(|db| {
            db.transaction(|tx| {
                tx.execute(
                    "UPDATE user_auth SET failed_attempts = ?1, locked_until = ?2
                     WHERE business_id = ?3 AND user_id = ?4",
                    params![
                        failures,
                        locked_until,
                        candidate.business_id,
                        candidate.user_id
                    ],
                )?;
                Ok(())
            })
        })
    }

    pub fn logout(&self) {
        let _gate = lock(&self.gate);
        *lock(&self.session) = None;
    }

    /// Checks expiry and the account, then records activity.
    fn authenticate(&self) -> Result<(Actor, SessionInfo), IdentityError> {
        let mut slot = lock(&self.session);
        let now = self.now();
        let Some(session) = slot.as_mut() else {
            return Err(IdentityError::NotAuthenticated);
        };
        if expired(session.started, now, ABSOLUTE_TIMEOUT)
            || expired(session.active, now, IDLE_TIMEOUT)
        {
            *slot = None;
            return Err(IdentityError::NotAuthenticated);
        }
        let row: Option<(String, bool, bool, bool)> = self.store.with_database(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT u.display_name, b.owner_user_id IS u.id, a.must_change,
                            b.owner_user_id IS u.id OR EXISTS(SELECT 1 FROM app_meta m WHERE m.key = 'device.in_charge' AND m.value = u.id)
                     FROM app_user u
                     JOIN business b ON b.id = u.business_id
                     JOIN user_auth a ON a.business_id = u.business_id AND a.user_id = u.id
                     WHERE u.business_id = ?1 AND u.id = ?2 AND a.auth_epoch = ?3
                       AND u.status = 'active' AND b.status = 'active'",
                    params![session.business_id, session.user_id, session.epoch],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
            })?)
        })?;
        let Some((display_name, is_owner, must_change_password, in_charge)) = row else {
            *slot = None;
            return Err(IdentityError::NotAuthenticated);
        };
        session.active = now;
        Ok((
            Actor {
                business_id: session.business_id.clone(),
                user_id: session.user_id.clone(),
                session_id: session.session_id.clone(),
                is_owner,
            },
            SessionInfo {
                user_id: session.user_id.clone(),
                display_name,
                is_owner,
                in_charge,
                must_change_password,
            },
        ))
    }

    pub fn current_session(&self) -> Result<SessionInfo, IdentityError> {
        self.authenticate().map(|(_, info)| info)
    }

    /// Replaces the signed-in person's own password and keeps them signed in.
    /// Any other open session of theirs ends.
    pub fn change_password(
        &self,
        current: Secret,
        new: Secret,
    ) -> Result<SessionInfo, IdentityError> {
        let _gate = lock(&self.gate);
        let (actor, info) = self.authenticate()?;
        password::check_policy(&new.0).map_err(|_| IdentityError::Invalid("newPassword"))?;
        let login: String = self.store.with_database(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT login FROM app_user WHERE business_id = ?1 AND id = ?2",
                    params![actor.business_id, actor.user_id],
                    |r| r.get(0),
                )
            })?)
        })?;
        let candidate = self.find(&login)?.ok_or(IdentityError::NotAuthenticated)?;
        let wait = (candidate.locked_until - self.unix()).min(MAX_LOCK_SECONDS);
        if wait > 0 {
            return Err(IdentityError::LockedOut {
                retry_after_seconds: wait,
            });
        }
        if current.0.len() > password::MAX_PASSWORD_BYTES
            || !password::verify(&current.0, &candidate.hash)
        {
            self.record_failure(&candidate)?;
            return Err(IdentityError::InvalidCredentials);
        }
        if *current.0 == *new.0 {
            return Err(IdentityError::Invalid("newPassword"));
        }
        let hash = password::hash(&new.0)?;
        let epoch: i64 = self.store.with_database(|db| {
            db.transaction(|tx| {
                let now: String = tx.query_row(&format!("SELECT {NOW}"), [], |r| r.get(0))?;
                staff::set_password(tx, &actor.business_id, &actor.user_id, &hash, false, &now)?;
                staff::password_changed(tx, &actor).map_err(|_| IdentityError::Internal)?;
                Ok::<_, IdentityError>(tx.query_row(
                    "SELECT auth_epoch FROM user_auth WHERE business_id = ?1 AND user_id = ?2",
                    params![actor.business_id, actor.user_id],
                    |r| r.get(0),
                )?)
            })
        })?;
        if let Some(session) = lock(&self.session).as_mut() {
            session.epoch = epoch;
        }
        Ok(SessionInfo {
            must_change_password: false,
            ..info
        })
    }

    fn require_owner(&self) -> Result<Actor, IdentityError> {
        let (actor, _) = self.authenticate()?;
        if !actor.is_owner {
            return Err(IdentityError::Forbidden);
        }
        Ok(actor)
    }

    pub fn profile(&self) -> Result<BusinessProfile, IdentityError> {
        let actor = self.require_owner()?;
        self.store.with_database(|db| {
            Ok(db.read(|c| {
                c.query_row(
                    "SELECT id, name, currency, time_zone, locale FROM business WHERE id = ?1",
                    [&actor.business_id],
                    |r| {
                        Ok(BusinessProfile {
                            id: r.get(0)?,
                            name: r.get(1)?,
                            currency: r.get(2)?,
                            time_zone: r.get(3)?,
                            locale: r.get(4)?,
                        })
                    },
                )
            })?)
        })
    }

    pub fn update_profile(&self, update: ProfileUpdate) -> Result<BusinessProfile, IdentityError> {
        let actor = self.require_owner()?;
        let name = text(&update.name, "name", 160)?;
        let time_zone = shaped(&update.time_zone, "timeZone", "/_+-")?;
        let locale = shaped(&update.locale, "locale", "-")?;
        self.store.with_database(|db| {
            db.transaction(|tx| {
                tx.execute(
                    &format!(
                        "UPDATE business SET name = ?1, time_zone = ?2, locale = ?3,
                         updated_at = {NOW} WHERE id = ?4"
                    ),
                    params![name, time_zone, locale, actor.business_id],
                )?;
                Ok::<_, IdentityError>(())
            })
        })?;
        self.profile()
    }
}

impl<S: Store, C: Clock> ActorProvider for Identity<S, C> {
    fn require_actor(&self) -> Result<Actor, ActorError> {
        match self.authenticate() {
            // A temporary password opens nothing but the form that replaces it.
            Ok((_, info)) if info.must_change_password => Err(ActorError::NotAuthenticated),
            Ok((actor, _)) => Ok(actor),
            Err(IdentityError::NotAuthenticated) => Err(ActorError::NotAuthenticated),
            Err(_) => Err(ActorError::Unavailable),
        }
    }
}
