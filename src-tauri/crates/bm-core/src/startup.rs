use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use serde::Serialize;

use crate::database::{DatabaseContext, DatabaseErrorCode, Initialization, LocalDatabase};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Environment,
    DatabaseInitialize,
    DatabaseVerify,
    Configuration,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub language: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DatabaseState {
    #[serde(rename_all = "camelCase")]
    Ready { schema_version: u32 },
    NotInstalled,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum StartupReport {
    #[serde(rename_all = "camelCase")]
    Started {
        app_version: String,
        database: DatabaseState,
        config: AppConfig,
    },
    Failed {
        step: Step,
        code: DatabaseErrorCode,
    },
}

/// Detail for the local log. It is deliberately not part of the report.
pub type LogSink<'a> = &'a dyn Fn(&str);

pub fn run_startup(
    database: &dyn LocalDatabase,
    data_dir: Result<PathBuf, String>,
    app_version: &str,
    log: LogSink<'_>,
) -> StartupReport {
    let fail = |step, code, detail: &str| {
        log(&format!("startup failed at {step:?} ({code:?}): {detail}"));
        StartupReport::Failed { step, code }
    };

    let data_dir = match data_dir.and_then(|dir| {
        std::fs::create_dir_all(&dir)
            .map(|()| dir)
            .map_err(|e| e.to_string())
    }) {
        Ok(dir) => dir,
        Err(e) => return fail(Step::Environment, DatabaseErrorCode::Internal, &e),
    };

    let context = DatabaseContext { data_dir };
    let initialized = catch_unwind(AssertUnwindSafe(|| database.initialize(&context)));
    let initialized = match initialized {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => return fail(Step::DatabaseInitialize, e.code, &e.detail),
        Err(_) => {
            return fail(Step::DatabaseInitialize, DatabaseErrorCode::Internal, "panic")
        }
    };

    let state = match initialized {
        Initialization::NotInstalled => DatabaseState::NotInstalled,
        Initialization::Ready => match catch_unwind(AssertUnwindSafe(|| database.verify())) {
            Ok(Ok(info)) => DatabaseState::Ready {
                schema_version: info.schema_version,
            },
            Ok(Err(e)) => return fail(Step::DatabaseVerify, e.code, &e.detail),
            Err(_) => return fail(Step::DatabaseVerify, DatabaseErrorCode::Internal, "panic"),
        },
    };

    StartupReport::Started {
        app_version: app_version.to_owned(),
        database: state,
        // Build defaults only. Business settings will come from the database.
        config: AppConfig { language: "en" },
    }
}
