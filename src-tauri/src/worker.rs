//! Quiet background work: scheduled backups and exchanging records.
//!
//! Nothing here is needed for daily work. A failure is logged and tried again
//! later, and the screens show what is overdue.

use std::sync::Arc;
use std::time::{Duration, Instant};

use business_manager_recovery::run_scheduled;
use business_manager_sync::{is_due, service_address, sync_once, Client, HttpTransport, SyncError};

use crate::database::EncryptedDatabase;
use crate::system_commands::{recovery_error, sync_error};

const PAUSE: Duration = Duration::from_secs(15);
/// After a failed backup, such as an unplugged drive.
const RETRY_BACKUP: Duration = Duration::from_secs(60 * 60);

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
}

impl Worker {
    pub fn new(database: Arc<EncryptedDatabase>) -> Self {
        Self {
            database,
            backup_after: None,
        }
    }

    pub fn round(&mut self) {
        if !self.database.is_open() {
            return;
        }
        self.back_up();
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
        let made = self.database.with_operations(|db| {
            run_scheduled(db, data_dir, env!("CARGO_PKG_VERSION")).map_err(recovery_error)
        });
        self.backup_after = match made {
            Ok(_) => None,
            Err(error) => {
                log::error!("scheduled backup: {error}");
                Some(Instant::now() + RETRY_BACKUP)
            }
        };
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
