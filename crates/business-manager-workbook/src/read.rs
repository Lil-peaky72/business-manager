//! Reads the list out of a file a person chose. The rows are only text here;
//! what they mean is decided by `business_manager_operations::import`.

use std::fs;
use std::path::Path;

use business_manager_operations::OpsError;
use business_manager_operations::import::{ImportKind, MAX_ROWS, Rows};
use calamine::{Data, Reader, open_workbook_auto_from_rs};

use crate::Result;

/// A list of a few thousand rows is far below this.
const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_COLUMNS: usize = 100;

fn refuse(message: impl Into<String>) -> OpsError {
    OpsError::invalid("file", message)
}

/// The filled rows of an Excel (`.xlsx`, `.xls`), LibreOffice (`.ods`) or CSV
/// file. The first one names the columns.
pub fn read_rows(path: &Path, kind: ImportKind) -> Result<Rows> {
    let size = fs::metadata(path)
        .map_err(|_| refuse("The file cannot be read. Close it in Excel and try again."))?
        .len();
    if size > MAX_FILE {
        return Err(refuse("The file is too large. A list is at most 20 MB."));
    }
    let bytes = fs::read(path)
        .map_err(|_| refuse("The file cannot be read. Close it in Excel and try again."))?;
    let is_csv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("txt"));
    let rows = if is_csv {
        csv(&bytes)
    } else {
        workbook(bytes, kind)?
    };
    let rows: Rows = rows
        .into_iter()
        .filter(|(_, cells)| cells.iter().any(|c| !c.trim().is_empty()))
        .collect();
    if rows.len() > MAX_ROWS + 1 {
        return Err(refuse(format!(
            "A file can have at most {MAX_ROWS} rows. Split it into smaller files."
        )));
    }
    Ok(rows)
}

fn workbook(bytes: Vec<u8>, kind: ImportKind) -> Result<Rows> {
    let not_a_list =
        || refuse("This is not an Excel or CSV file. Save the list as .xlsx and try again.");
    let mut book =
        open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).map_err(|_| not_a_list())?;
    let names = book.sheet_names();
    // The example file has the list on a sheet with this name; others have it first.
    let sheet = names
        .iter()
        .find(|name| name.eq_ignore_ascii_case(kind.title()))
        .or_else(|| names.first())
        .ok_or_else(not_a_list)?
        .clone();
    let range = book.worksheet_range(&sheet).map_err(|_| not_a_list())?;
    let (top, left) = range.start().unwrap_or((0, 0));
    if range.width() + left as usize > MAX_COLUMNS || range.height() > 100_000 {
        return Err(refuse(
            "The sheet is larger than a list. Copy only the list into a new file.",
        ));
    }
    Ok(range
        .rows()
        .enumerate()
        .map(|(index, cells)| (top + index as u32 + 1, cells.iter().map(text).collect()))
        .collect())
}

/// What the cell shows, without Excel's rounding noise.
fn text(cell: &Data) -> String {
    match cell {
        Data::String(value) | Data::DateTimeIso(value) | Data::DurationIso(value) => {
            value.trim().to_owned()
        }
        Data::Int(value) => value.to_string(),
        Data::Float(value) => number(*value),
        Data::Bool(value) => if *value { "yes" } else { "no" }.to_owned(),
        Data::DateTime(moment) if moment.is_duration() => number(moment.as_f64()),
        Data::DateTime(moment) => {
            let (year, month, day, ..) = moment.to_ymd_hms_milli();
            format!("{year:04}-{month:02}-{day:02}")
        }
        Data::Error(_) => "#ERROR".to_owned(),
        Data::Empty => String::new(),
    }
}

/// 1500, 12.5 and never 1.5e3 or 0.30000000000000004.
fn number(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

/// Comma, semicolon or tab, with quotes, as Excel saves it.
fn csv(bytes: &[u8]) -> Rows {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // Older Excel saves its own alphabet; letters beyond ASCII map one to one.
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    let first = text.lines().next().unwrap_or_default();
    let separator = [',', ';', '\t']
        .into_iter()
        .max_by_key(|s| first.matches(*s).count())
        .unwrap_or(',');
    let mut rows: Rows = Vec::new();
    let (mut cells, mut cell) = (Vec::new(), String::new());
    let (mut quoted, mut line, mut start) = (false, 1_u32, 1_u32);
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '"' if quoted && signs.peek() == Some(&'"') => {
                signs.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\n' if !quoted => {
                cells.push(std::mem::take(&mut cell).trim().to_owned());
                rows.push((start, std::mem::take(&mut cells)));
                line += 1;
                start = line;
            }
            '\r' if !quoted => {}
            sign if sign == separator && !quoted => {
                cells.push(std::mem::take(&mut cell).trim().to_owned());
            }
            sign => {
                if sign == '\n' {
                    line += 1;
                }
                cell.push(sign);
            }
        }
    }
    if !cell.is_empty() || !cells.is_empty() {
        cells.push(cell.trim().to_owned());
        rows.push((start, cells));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::{csv, number};

    #[test]
    fn numbers_read_as_people_wrote_them() {
        for (value, shown) in [
            (1500.0, "1500"),
            (0.1 + 0.2, "0.3"),
            (6_001_234_567_890.0, "6001234567890"),
            (12.5, "12.5"),
            (-0.0, "0"),
        ] {
            assert_eq!(number(value), shown);
        }
    }

    #[test]
    fn csv_keeps_quotes_commas_lines_and_row_numbers() {
        let rows =
            csv(b"\xEF\xBB\xBFName;Note\r\n\"Juma; \"\"Big\"\"\";\"two\nlines\"\r\nAsha;\r\n");
        assert_eq!(
            rows[1],
            (2, vec!["Juma; \"Big\"".into(), "two\nlines".into()])
        );
        assert_eq!(rows[2], (4, vec!["Asha".into(), String::new()]));
        assert_eq!(csv(b"a,b")[0].1, ["a", "b"]);
    }
}
