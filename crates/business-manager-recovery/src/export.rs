//! Gives the owner every record as plain files, whatever happens to the program.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use bm_core::actor::Actor;
use business_manager_db::Database;
use business_manager_db::outbox::{BRANCH_TABLES, SHARED_TABLES};
use business_manager_operations::context;
use business_manager_operations::reports::csv_field;
use business_manager_workbook::write_records;
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde::Serialize;
use serde_json::json;

use crate::Result;
use crate::backup::usable_folder;
use crate::code::require_owner;

/// The file to open first.
pub const WORKBOOK: &str = "All records.xlsx";
/// Every column of every record, for another program or a specialist.
pub const COMPLETE_COPY: &str = "Complete copy";

const ABOUT: &str = "All records of your business.

THESE FILES ARE NOT LOCKED. Anyone who has them can read them. Keep them in a safe place.

All records.xlsx
  Open this one in Excel. It has a sheet for products, customers, sales, payments,
  suppliers, expenses and the rest, with names, dates and amounts in shillings.

Complete copy
  Every column of every record, for an accountant's program or to move to another system.
  Most people never need it. Every file is CSV in UTF-8 with the names of the columns in the first line.
  Columns ending in _id join the files together.
  Columns ending in _minor are money in cents: 100000 is 1,000 shillings.
  Quantities ending in _base count the smallest unit of the product.
  Times are UTC.

Passwords and keys are in none of these files.
";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub folder: String,
    pub files: usize,
    pub rows: usize,
}

fn table(connection: &Connection, name: &str, out: &mut impl Write) -> Result<usize> {
    let mut statement = connection.prepare(&format!("SELECT * FROM {name} ORDER BY rowid"))?;
    let columns: Vec<(usize, String)> = statement
        .column_names()
        .map(str::to_owned)
        .enumerate()
        .filter(|(_, column)| column != "password_hash")
        .collect();
    let header: Vec<&str> = columns.iter().map(|(_, name)| name.as_str()).collect();
    write!(out, "{}\r\n", header.join(","))?;
    let mut rows = statement.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        for (position, (index, _)) in columns.iter().enumerate() {
            if position > 0 {
                write!(out, ",")?;
            }
            match row.get_ref(*index)? {
                ValueRef::Null => {}
                ValueRef::Integer(value) => write!(out, "{value}")?,
                ValueRef::Real(value) => write!(out, "{value}")?,
                ValueRef::Text(value) => {
                    write!(out, "{}", csv_field(&String::from_utf8_lossy(value), true))?;
                }
                ValueRef::Blob(value) => write!(out, "{}", hex::encode(value))?,
            }
        }
        write!(out, "\r\n")?;
        count += 1;
    }
    Ok(count)
}

/// Writes every record into a new folder inside `folder`. It works in every
/// licence state and while the computer is recovering or cut off. `source` may
/// be a second connection, so daily work goes on meanwhile.
pub fn write_everything(
    source: &Database,
    actor: &Actor,
    data_dir: &Path,
    folder: &str,
) -> Result<ExportResult> {
    let folder = usable_folder(folder, data_dir)?;
    let stamp: String = context::read(source, actor, |session| {
        require_owner(session)?;
        Ok(session.connection().query_row(
            "SELECT strftime('%Y-%m-%d %H-%M-%S','now','localtime')",
            [],
            |row| row.get(0),
        )?)
    })?;
    let target = folder.join(format!("Business Manager records {stamp}"));
    fs::create_dir(&target)?;
    let result = (|| {
        fs::write(target.join("READ ME.txt"), ABOUT)?;
        write_records(source, actor, &target.join(WORKBOOK))?;
        complete_copy(source, &target.join(COMPLETE_COPY))
    })();
    match result {
        Ok((files, rows)) => Ok(ExportResult {
            folder: target.to_string_lossy().into_owned(),
            files: files + 1,
            rows,
        }),
        Err(error) => {
            let _ = fs::remove_dir_all(&target);
            Err(error)
        }
    }
}

fn complete_copy(source: &Database, target: &Path) -> Result<(usize, usize)> {
    fs::create_dir(target)?;
    source.read(|c| {
        Ok((|| -> Result<(usize, usize)> {
            let (mut files, mut rows) = (0, 0);
            for name in SHARED_TABLES.iter().chain(&BRANCH_TABLES) {
                let mut out = BufWriter::new(File::create(target.join(format!("{name}.csv")))?);
                // Lets spreadsheets recognise UTF-8.
                out.write_all("\u{feff}".as_bytes())?;
                rows += table(c, name, &mut out)?;
                out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
                files += 1;
            }
            Ok((files, rows))
        })())
    })?
}

/// Notes in the history that the owner took the records out.
pub fn record_export(db: &mut Database, actor: &Actor, done: &ExportResult) -> Result<()> {
    let may_record: bool = db.read(|c| {
        c.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sync_connection WHERE status<>'active')",
            [],
            |row| row.get(0),
        )
    })?;
    if may_record {
        context::write(db, actor, "Export all records", |session| {
            session.audit_event(
                "backup.records_exported",
                "business",
                Some(&session.business_id),
                Some(json!({"files": done.files, "rows": done.rows})),
            )
        })?;
    }
    Ok(())
}

/// Both steps on one connection.
pub fn export_everything(
    db: &mut Database,
    actor: &Actor,
    data_dir: &Path,
    folder: &str,
) -> Result<ExportResult> {
    let done = write_everything(db, actor, data_dir, folder)?;
    record_export(db, actor, &done)?;
    Ok(done)
}
