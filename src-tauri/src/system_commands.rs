//! Commands for the central service, the licence, and backup and recovery.
//!
//! Two of them work without a sign-in, because they are needed when nobody can
//! sign in: restoring a backup and resetting the owner's password. Both need the
//! owner's recovery code. While a working business is open here, restoring also
//! needs the owner's sign-in.

use std::path::Path;
use std::sync::Arc;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_licensing::installed::{self, LicenceStatus, Notice};
use business_manager_operations::insight::{self, Health};
use business_manager_operations::{context, OpsError};
use business_manager_recovery::{
    self as recovery, BackupFile, BackupSettings, BackupStatus, Details, ExportResult, NewCode,
    Planned, RecoveryError, RestoreReport,
};
use business_manager_sync::{
    self as sync, AllBranches, BranchInput, Client, ConflictView, DeviceView, HttpTransport,
    Invitation, JoinRequest, Outcome, RecoveryReport, StockEverywhere, SyncError, SyncStatus,
};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use tauri::State;
use zeroize::Zeroizing;

use crate::database::EncryptedDatabase;
use crate::identity::{IdentityState, Service};
use crate::licence_fetch;
use crate::support::{self, SupportContact};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A password or code in transit: wiped on drop and never printed.
#[derive(Deserialize)]
#[serde(from = "String")]
pub struct Hidden(Zeroizing<String>);

impl From<String> for Hidden {
    fn from(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

pub fn sync_error(error: SyncError) -> OpsError {
    match error {
        SyncError::Records(error) => error,
        SyncError::Refused { message, .. } => OpsError::Conflict(message),
        SyncError::Offline(detail) => {
            log::warn!("central service: {detail}");
            OpsError::conflict("The central service cannot be reached. Work continues here; try again later.")
        }
        SyncError::Untrusted => OpsError::conflict(
            "The answer did not come from your central service. Check the address and the code, and do not continue if they are right.",
        ),
        SyncError::NotConnected => OpsError::conflict("This computer is not connected to a central service."),
    }
}

pub fn recovery_error(error: RecoveryError) -> OpsError {
    match error {
        RecoveryError::Records(error) => error,
        RecoveryError::WrongCode => OpsError::invalid("code", "That code does not open this backup."),
        RecoveryError::File(detail) => {
            log::error!("recovery: {detail}");
            OpsError::conflict("A file could not be read or written. Check the drive and its free space, then try again.")
        }
        RecoveryError::Inconsistent(checks) => {
            log::error!("recovery: records disagree: {checks}");
            OpsError::conflict("The records in this copy do not agree with each other. It was not used.")
        }
        RecoveryError::Damaged => {
            OpsError::conflict("This file is not a complete backup, or it was changed. Try another one.")
        }
        RecoveryError::Newer => OpsError::conflict(
            "This backup was made by a newer version of Business Manager. Install that version first.",
        ),
    }
}

/// Writes a backup beside the daily work, then lists it.
pub(crate) fn make_backup(
    database: &EncryptedDatabase,
    planned: Planned,
    data_dir: &Path,
) -> Result<BackupFile, OpsError> {
    let written = database.beside(|db| {
        planned
            .write(db, data_dir, APP_VERSION)
            .map_err(recovery_error)
    })?;
    database.with_operations(|db| written.record(db).map_err(recovery_error))
}

struct Host {
    identity: Arc<Service>,
    database: Arc<EncryptedDatabase>,
}

impl Host {
    /// Resolved before the database is locked: the identity service uses it too.
    fn actor(&self) -> Result<Actor, OpsError> {
        self.identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)
    }

    fn client(&self, address: &str) -> Result<Client, OpsError> {
        let transport = HttpTransport::new(address).map_err(sync_error)?;
        Ok(Client::new(
            Box::new(transport),
            &self.database.device_key()?,
        ))
    }

    /// For the service this computer is already connected to.
    fn connected_client(&self) -> Result<Client, OpsError> {
        let address = self
            .database
            .with_operations(|db| sync::service_address(db).map_err(sync_error))?
            .ok_or_else(|| sync_error(SyncError::NotConnected))?;
        self.client(&address)
    }

    fn signing_key(&self) -> Result<SigningKey, OpsError> {
        Ok(SigningKey::from_bytes(&self.database.device_key()?))
    }

    fn data_dir(&self) -> Result<&Path, OpsError> {
        self.database.data_dir()
    }

    fn recovery<T>(
        &self,
        work: impl FnOnce(&mut business_manager_db::Database, &Path) -> Result<T, RecoveryError>,
    ) -> Result<T, OpsError> {
        let data_dir = self.data_dir()?;
        self.database
            .with_operations(|db| work(db, data_dir).map_err(recovery_error))
    }

    /// Swaps files in and ends the session, whose records may be gone.
    fn replace_with(&self, prepared: recovery::Prepared) -> Result<(), OpsError> {
        let done = self.database.replace_with(prepared);
        self.identity.logout();
        done.map_err(|error| {
            log::error!("replacing the database: {}", error.detail);
            OpsError::conflict("Close Business Manager and open it again to finish.")
        })
    }
}

async fn run<T: Send + 'static>(
    identity: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    operation: impl FnOnce(&Host) -> Result<T, OpsError> + Send + 'static,
) -> Result<T, OpsError> {
    let host = Host {
        identity: identity.inner().clone(),
        database: database.inner().clone(),
    };
    let result = tauri::async_runtime::spawn_blocking(move || operation(&host))
        .await
        .map_err(|e| OpsError::Storage(e.to_string()))?;
    if let Err(OpsError::Storage(detail)) = &result {
        log::error!("operation failed: {detail}");
    }
    result
}

/// Shown before anyone signs in, so it holds only the names on the door.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInPlace {
    business_name: String,
    /// The branch this computer belongs to, once there are several.
    branch_name: Option<String>,
    /// Invitations can be used here.
    takes_invitations: bool,
    /// A branch manager looks after this computer, and not the owner.
    by_manager: bool,
}

impl SignInPlace {
    fn read(connection: &rusqlite::Connection) -> rusqlite::Result<Self> {
        connection.query_row(
            "SELECT b.name,c.status IS 'active',
                    (SELECT r.name FROM device d JOIN branch r ON r.business_id=d.business_id AND r.id=d.branch_id
                     WHERE d.business_id=c.business_id AND d.id=c.device_id)
                     AS branch
             FROM business b LEFT JOIN sync_connection c ON c.id=1 LIMIT 1",
            [],
            |row| {
                Ok(Self {
                    business_name: row.get(0)?,
                    takes_invitations: row.get(1)?,
                    branch_name: row.get(2)?,
                    by_manager: context::person_in_charge(connection)?.is_some(),
                })
            },
        )
    }
}

macro_rules! commands {
    ($($(#[$note:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $out:ty => |$host:ident| $body:expr;)*) => {$(
        $(#[$note])*
        #[tauri::command]
        pub async fn $name(
            identity: State<'_, IdentityState>,
            database: State<'_, Arc<EncryptedDatabase>>,
            $($arg: $ty),*
        ) -> Result<$out, OpsError> {
            run(identity, database, move |$host| $body).await
        }
    )*};
}

commands! {
    sync_status() -> SyncStatus => |host| {
        let actor = host.actor()?;
        host.database.with_operations(|db| sync::status(db, &actor).map_err(sync_error))
    };
    connect_service(server_url: String, code: Hidden) -> () => |host| {
        let actor = host.actor()?;
        let client = host.client(&server_url)?;
        sync::connect(&host.database, &actor, &client, &server_url, &code.0).map_err(sync_error)
    };
    /// For a computer that holds no business yet, so there is no one to sign in.
    /// Returns the username to sign in with.
    join_service(server_url: String, code: Hidden, password: Hidden) -> String => |host| {
        let client = host.client(&server_url)?;
        let request = JoinRequest { server_url: &server_url, code: &code.0, password: &password.0 };
        sync::join(&host.database, &client, &request).map_err(sync_error)
    };
    /// For someone with an invitation, on a computer that has already joined.
    accept_invitation(code: Hidden, password: Hidden) -> String => |host| {
        sync::accept(&host.database, &host.connected_client()?, &code.0, &password.0).map_err(sync_error)
    };
    /// What the sign-in page says about this computer.
    sign_in_place() -> SignInPlace => |host| {
        host.database.with_operations(|db| Ok(db.read(SignInPlace::read)?))
    };
    sync_now() -> Outcome => |host| {
        host.actor()?;
        sync::sync_once(&host.database, &host.connected_client()?).map_err(sync_error)
    };
    open_branch(input: BranchInput) -> Invitation => |host| {
        let actor = host.actor()?;
        sync::open_branch(&host.database, &actor, &input).map_err(sync_error)
    };
    /// Without a person, for the owner who asks.
    invite_person(user_id: Option<String>, branch_id: String) -> Invitation => |host| {
        let actor = host.actor()?;
        sync::invite_person(&host.database, &actor, user_id.as_deref(), &branch_id).map_err(sync_error)
    };
    list_computers() -> Vec<DeviceView> => |host| {
        let actor = host.actor()?;
        sync::devices(&host.database, &actor, &host.connected_client()?).map_err(sync_error)
    };
    all_branches(date_from: String, date_to: String) -> AllBranches => |host| {
        let actor = host.actor()?;
        sync::all_branches(&host.database, &actor, &host.connected_client()?, &date_from, &date_to).map_err(sync_error)
    };
    stock_everywhere(search: String) -> StockEverywhere => |host| {
        let actor = host.actor()?;
        sync::stock_everywhere(&host.database, &actor, &host.connected_client()?, &search).map_err(sync_error)
    };
    disconnect_computer(device_id: String, reason: String) -> () => |host| {
        let actor = host.actor()?;
        sync::revoke_device(&host.database, &actor, &device_id, &reason).map_err(sync_error)
    };
    list_sync_conflicts() -> Vec<ConflictView> => |host| {
        let actor = host.actor()?;
        host.database.with_operations(|db| sync::conflicts(db, &actor).map_err(sync_error))
    };
    resolve_sync_conflict(id: String, keep: String, note: String) -> () => |host| {
        let actor = host.actor()?;
        host.database.with_operations(|db| sync::resolve(db, &actor, &id, &keep, &note).map_err(sync_error))
    };
    catch_up_after_restore(code: Hidden) -> RecoveryReport => |host| {
        host.owner()?;
        sync::recover(&host.database, &host.connected_client()?, &code.0).map_err(sync_error)
    };
    finish_restore(note: String) -> () => |host| {
        let actor = host.actor()?;
        sync::finish_recovery(&host.database, &actor, &host.connected_client()?, &note).map_err(sync_error)
    };

    /// For everyone who signs in, before anything else is shown.
    licence_notice() -> Notice => |host| {
        let actor = host.actor()?;
        host.database.with_operations(|db| installed::notice(db, &actor, host.database.licence_keys()))
    };
    licence_notice_seen() -> () => |host| {
        let actor = host.actor()?;
        host.database.with_operations(|db| installed::notice_seen(db, &actor))
    };
    /// The vendor's email and phone, also for someone who cannot sign in.
    support_contact() -> SupportContact => |host| Ok(support::contact(host.database.licence_keys()));
    /// Opens WhatsApp or the email program with a message to the vendor. While
    /// the business waits for an approval, the owner's message brings the
    /// licence request, so nothing has to be copied.
    open_support(by: support::By, message: String) -> () => |host| {
        let request = host.actor().and_then(|actor| {
            let (trusted, key) = (host.database.licence_keys(), host.signing_key()?);
            host.database.with_operations(|db| {
                let now = installed::licence_status(db, &actor, trusted, &key)?;
                if !now.trial && !now.closed { return Ok(None); }
                installed::activation_request(db, &actor, &key, APP_VERSION).map(Some)
            })
        });
        let message: String = message.chars().take(500).collect();
        let message = match request {
            Ok(Some(request)) => format!("{message}\n\n{request}"),
            // Staff may ask for help too, without the request.
            Ok(None) | Err(_) => message,
        };
        let address = support::address(host.database.licence_keys(), by, &message)?;
        #[cfg(target_os = "android")]
        let opened = tauri_plugin_phone::open(&address);
        #[cfg(not(target_os = "android"))]
        let opened = tauri_plugin_opener::open_url(address, None::<&str>);
        opened.map_err(|error| {
            log::warn!("support: {error}");
            OpsError::conflict("That could not be opened. Use the number or address shown here.")
        })
    };
    licence_status() -> LicenceStatus => |host| {
        let (actor, key) = (host.actor()?, host.signing_key()?);
        host.database.with_operations(|db| installed::licence_status(db, &actor, host.database.licence_keys(), &key))
    };
    licence_request() -> String => |host| {
        let (actor, key) = (host.actor()?, host.signing_key()?);
        host.database.with_operations(|db| installed::activation_request(db, &actor, &key, APP_VERSION))
    };
    import_licence(text: String) -> LicenceStatus => |host| {
        let (actor, key) = (host.actor()?, host.signing_key()?);
        host.database.with_licence(|db| installed::import_licence(db, &actor, host.database.licence_keys(), &key, &text))
    };

    /// Fetches the vendor's newest approval now instead of waiting.
    fetch_licence() -> LicenceStatus => |host| {
        host.owner()?;
        match licence_fetch::fetch(&host.database) {
            Err(OpsError::NotFound(_)) => return Err(OpsError::conflict(
                "Your vendor has not approved this business yet. Send the request below first.",
            )),
            other => other?,
        };
        let (actor, key) = (host.actor()?, host.signing_key()?);
        host.database.with_operations(|db| installed::licence_status(db, &actor, host.database.licence_keys(), &key))
    };

    /// The last daily check, or a new one. It runs beside the daily work.
    system_health(again: bool) -> Health => |host| {
        let actor = host.actor()?;
        let last = host.database.with_operations(|db| insight::last_health(db, &actor))?;
        match last {
            Some(health) if !again => Ok(health),
            _ => host.database.check_health(),
        }
    };

    backup_status() -> BackupStatus => |host| {
        let actor = host.actor()?;
        host.recovery(|db, data| recovery::status(db, &actor, data))
    };
    new_recovery_code() -> NewCode => |host| {
        let actor = host.actor()?;
        host.recovery(|db, _| recovery::new_code(db, &actor))
    };
    confirm_recovery_code(id: String, code: Hidden) -> () => |host| {
        let actor = host.actor()?;
        host.recovery(|db, _| recovery::confirm_code(db, &actor, &id, &code.0))
    };
    set_backup_settings(input: BackupSettings) -> () => |host| {
        let actor = host.actor()?;
        host.recovery(|db, data| recovery::set_backup_settings(db, &actor, data, &input))
    };
    back_up_now() -> BackupFile => |host| {
        let actor = host.actor()?;
        let planned = host.recovery(|db, _| recovery::plan_now(db, &actor))?;
        make_backup(&host.database, planned, host.data_dir()?)
    };
    /// Shows what a backup holds before it replaces anything.
    inspect_backup(path: String, code: Hidden) -> Details => |host| {
        host.may_restore()?;
        recovery::open_backup(Path::new(&path), &code.0, &host.data_dir()?.join(recovery::WORK)).map_err(recovery_error)
    };
    restore_backup(path: String, code: Hidden) -> RestoreReport => |host| {
        host.may_restore()?;
        let (prepared, report) = recovery::prepare_restore(
            Path::new(&path), &code.0, host.data_dir()?, host.database.protector(),
        ).map_err(recovery_error)?;
        host.replace_with(prepared)?;
        Ok(report)
    };
    /// Signs everyone out. The records are unchanged.
    change_database_key() -> () => |host| {
        let actor = host.actor()?;
        let protector = host.database.protector();
        let prepared = host.recovery(|db, data| recovery::prepare_rotation(db, &actor, data, protector))?;
        host.replace_with(prepared)
    };
    export_all_records(folder: String) -> ExportResult => |host| {
        let actor = host.actor()?;
        let data = host.data_dir()?;
        let done = host.database.beside(|db| recovery::write_everything(db, &actor, data, &folder).map_err(recovery_error))?;
        host.recovery(|db, _| recovery::record_export(db, &actor, &done))?;
        Ok(done)
    };
    reset_owner_password(code: Hidden, new_password: Hidden) -> () => |host| {
        host.recovery(|db, _| recovery::reset_owner_password(db, &code.0, &new_password.0))?;
        host.identity.logout();
        Ok(())
    };
}

impl Host {
    fn owner(&self) -> Result<(), OpsError> {
        let actor = self.actor()?;
        self.database
            .with_operations(|db| context::read(db, &actor, |session| session.require_in_charge()))
    }

    /// A working business is replaced only by whoever is in charge here. On a new
    /// computer, or when the records cannot be opened, the code is enough.
    fn may_restore(&self) -> Result<(), OpsError> {
        if self.database.is_open() && self.identity.is_registered().unwrap_or(true) {
            self.owner()
        } else {
            Ok(())
        }
    }
}
