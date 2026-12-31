//! Quiet background work: scheduled backups, the daily check of all records,
//! looking for a licence, and exchanging records.
//!
//! Nothing here is needed for daily work. A failure is logged and tried again
//! later, and the screens show what is overdue.

use std::sync::Arc;
use std::time::{Duration, Instant};

use business_manager_licensing::installed;
use business_manager_operations::{insight, OpsError};
use business_manager_recovery::plan_scheduled;
use business_manager_sync::{is_due, service_address, sync_once, Client, HttpTransport, SyncError};

use crate::database::EncryptedDatabase;
use crate::licence_fetch;
use crate::system_commands::{make_backup, recovery_error, sync_error};
use crate::vendor_notice::{self, Channel};

const PAUSE: Duration = Duration::from_secs(15);
/// How often to look for a renewed, paused or withdrawn licence.
const LICENCE_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
const RETRY_LICENCE: Duration = Duration::from_secs(15 * 60);
/// Closed until it is online: someone is waiting in front of it.
const RETRY_WAITING: Duration = Duration::from_secs(60);
/// After a failed backup, such as an unplugged drive.
const RETRY_BACKUP: Duration = Duration::from_secs(60 * 60);
/// How often to see whether a notice for the vendor is due, so that a business
/// that was just set up is told within a minute or two. Nothing is sent for the look.
const NOTICE_EVERY: Duration = Duration::from_secs(60);
const RETRY_NOTICE: Duration = Duration::from_secs(15 * 60);
const NOTE_DAY_EVERY: Duration = Duration::from_secs(10 * 60);

pub fn start(database: Arc<EncryptedDatabase>) {
    let spawned = std::thread::Builder::new()
        .name("background".to_owned())
        .spawn(move || {
            let mut worker = Worker::new(database);
            loop {
                std::thread::sleep(PAUSE);
                worker.round();
            }
        });
    if let Err(error) = spawned {
        log::error!("background work did not start: {error}");
    }
}

pub struct Worker {
    database: Arc<EncryptedDatabase>,
    backup_after: Option<Instant>,
    licence_after: Option<Instant>,
    health_after: Option<Instant>,
    notice_after: Option<Instant>,
    channel: Option<Channel>,
    /// Up to here the time that the program was open is noted.
    noted: Instant,
}

impl Worker {
    pub fn new(database: Arc<EncryptedDatabase>) -> Self {
        Self {
            database,
            backup_after: None,
            licence_after: None,
            health_after: None,
            notice_after: None,
            channel: Channel::built_in(),
            noted: Instant::now(),
        }
    }

    pub fn round(&mut self) {
        if !self.database.is_open() {
            return;
        }
        self.back_up();
        self.check_health();
        self.note_day();
        self.look_for_licence();
        self.tell_vendor();
        if let Err(error) = self.exchange() {
            log::warn!("sync: {}", sync_error(error));
        }
    }

    fn back_up(&mut self) {
        if self.backup_after.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let Ok(data_dir) = self.database.data_dir() else {
            return;
        };
        let made = self
            .database
            .with_operations(|db| plan_scheduled(db).map_err(recovery_error))
            .and_then(|planned| {
                planned.map_or(Ok(()), |planned| {
                    make_backup(&self.database, planned, data_dir).map(|_| ())
                })
            });
        self.backup_after = match made {
            Ok(()) => None,
            Err(error) => {
                log::error!("scheduled backup: {error}");
                Some(Instant::now() + RETRY_BACKUP)
            }
        };
    }

    /// Once a day, beside the daily work.
    fn check_health(&mut self) {
        if self.health_after.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let checked = self
            .database
            .with_operations(|db| insight::health_is_due(db))
            .and_then(|due| {
                if due {
                    self.database.check_health().map(|_| ())
                } else {
                    Ok(())
                }
            });
        self.health_after = checked.err().map(|error| {
            log::error!("daily check: {error}");
            Instant::now() + RETRY_BACKUP
        });
    }

    /// Notes the day and how long the program was open, so that a licence ends
    /// on its day without internet, and also if the clock stands still.
    fn note_day(&mut self) {
        let open_for = self.noted.elapsed();
        if open_for < NOTE_DAY_EVERY {
            return;
        }
        let trusted = self.database.licence_keys();
        if let Err(error) = self
            .database
            .with_licence(|db| installed::note_use(db, trusted, open_for))
        {
            log::warn!("licence: {error}");
        }
        self.noted += open_for;
    }

    /// That this business uses the program; never what it records.
    fn tell_vendor(&mut self) {
        let Some(channel) = &self.channel else {
            return;
        };
        if self.notice_after.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let pause = match vendor_notice::send(&self.database, channel) {
            Ok(_) => NOTICE_EVERY,
            // Offline is ordinary, so this is no warning.
            Err(error) => {
                log::info!("notice: {error}");
                RETRY_NOTICE
            }
        };
        self.notice_after = Some(Instant::now() + pause);
    }

    fn look_for_licence(&mut self) {
        if self.database.licence_keys().address.is_none()
            || self.licence_after.is_some_and(|at| Instant::now() < at)
        {
            return;
        }
        let pause = match licence_fetch::fetch(&self.database) {
            Ok(changed) => {
                if changed {
                    log::info!("a newer licence was received");
                }
                LICENCE_EVERY
            }
            // Not approved yet: a new customer is waiting for it.
            Err(OpsError::NotFound(_)) => RETRY_LICENCE,
            Err(error) => {
                log::warn!("licence: {error}");
                let trusted = self.database.licence_keys();
                match self
                    .database
                    .with_operations(|db| installed::closed_by(db, trusted))
                {
                    Ok(Some(OpsError::NeedsInternet)) => RETRY_WAITING,
                    _ => RETRY_LICENCE,
                }
            }
        };
        self.licence_after = Some(Instant::now() + pause);
    }

    fn exchange(&self) -> Result<(), SyncError> {
        use business_manager_sync::Store;
        let address = self.database.with(|db| {
            Ok(if is_due(db)? {
                service_address(db)?
            } else {
                None
            })
        })?;
        let Some(address) = address else {
            return Ok(());
        };
        let client = Client::new(
            Box::new(HttpTransport::new(&address)?),
            &self.database.device_key()?,
        );
        sync_once(&self.database, &client).map(|_| ())
    }
}
