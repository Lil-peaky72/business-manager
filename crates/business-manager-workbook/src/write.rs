//! What every sheet has in common, saved reports, and the example file.

use std::path::Path;

use business_manager_operations::import::ImportKind;
use business_manager_operations::reports::{Cell, ReportTable};
use rust_xlsxwriter::{
    Color, DocProperties, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet,
};

use crate::{Result, failed};

/// Excel's own limit, with room for the heading.
pub(crate) const ROWS_PER_SHEET: u32 = 1_048_000;

pub(crate) struct Looks {
    pub title: Format,
    pub head: Format,
    pub whole: Format,
    pub cents: Format,
    pub date: Format,
    pub time: Format,
    pub text: Format,
    pub bold: Format,
    pub wrap: Format,
}

impl Looks {
    pub fn new() -> Self {
        let green = Color::RGB(0x1B_5E_3A);
        Self {
            title: Format::new().set_bold().set_font_size(14),
            head: Format::new()
                .set_bold()
                .set_font_color(Color::White)
                .set_background_color(green)
                .set_border_bottom(FormatBorder::Thin)
                .set_align(FormatAlign::VerticalCenter),
            whole: Format::new().set_num_format("#,##0"),
            cents: Format::new().set_num_format("#,##0.00"),
            date: Format::new().set_num_format("yyyy-mm-dd"),
            time: Format::new().set_num_format("yyyy-mm-dd hh:mm"),
            text: Format::new().set_num_format("@"),
            bold: Format::new().set_bold(),
            wrap: Format::new().set_text_wrap().set_align(FormatAlign::Top),
        }
    }
}

pub(crate) fn excel<T>(result: std::result::Result<T, rust_xlsxwriter::XlsxError>) -> Result<T> {
    result.map_err(|e| failed("writing an Excel file", e))
}

/// Money in the smallest unit becomes an amount, with cents only when there are any.
pub(crate) fn money(
    sheet: &mut Worksheet,
    looks: &Looks,
    row: u32,
    column: u16,
    minor: i64,
) -> Result<()> {
    number(sheet, looks, row, column, minor, 2, minor % 100 == 0)
}

/// `value / 10^scale`. Excel holds numbers as floating point; this is the last
/// step, and nothing is calculated with the result here.
fn number(
    sheet: &mut Worksheet,
    looks: &Looks,
    row: u32,
    column: u16,
    value: i64,
    scale: u32,
    whole: bool,
) -> Result<()> {
    let shown = value as f64 / 10_f64.powi(scale as i32);
    let format = if whole { &looks.whole } else { &looks.cents };
    excel(sheet.write_number_with_format(row, column, shown, format)).map(|_| ())
}

pub(crate) fn quantity(
    sheet: &mut Worksheet,
    looks: &Looks,
    row: u32,
    column: u16,
    value: i64,
    scale: u32,
) -> Result<()> {
    if value % 10_i64.pow(scale) == 0 {
        return number(sheet, looks, row, column, value, scale, true);
    }
    let shown = value as f64 / 10_f64.powi(scale as i32);
    excel(sheet.write_number(row, column, shown)).map(|_| ())
}

/// A day or a moment; anything else stays the text it is.
pub(crate) fn when(
    sheet: &mut Worksheet,
    looks: &Looks,
    row: u32,
    column: u16,
    text: &str,
) -> Result<()> {
    let format = if text.len() > 10 {
        &looks.time
    } else {
        &looks.date
    };
    match ExcelDateTime::parse_from_str(text) {
        Ok(moment) => excel(sheet.write_datetime_with_format(row, column, &moment, format)),
        Err(_) => excel(sheet.write_string(row, column, text)),
    }
    .map(|_| ())
}

pub(crate) fn heading(
    sheet: &mut Worksheet,
    looks: &Looks,
    row: u32,
    names: &[&str],
) -> Result<()> {
    excel(sheet.set_row_height(row, 20))?;
    for (column, name) in names.iter().enumerate() {
        excel(sheet.write_string_with_format(row, column as u16, *name, &looks.head))?;
    }
    Ok(())
}

pub(crate) fn about_file(title: &str) -> DocProperties {
    DocProperties::new()
        .set_title(title)
        .set_author("Business Manager")
}

/// One report as a workbook, with the same figures as on the screen.
pub fn write_report(report: &ReportTable, path: &Path) -> Result<()> {
    let looks = Looks::new();
    let mut book = Workbook::new();
    book.set_properties(&about_file(report.report.title));
    let sheet = book.add_worksheet();
    // A sheet's name is short and may not hold some signs.
    let name: String = report
        .report
        .title
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .take(31)
        .collect();
    excel(sheet.set_name(name))?;
    let about = &report.report;
    excel(sheet.write_string_with_format(0, 0, about.title, &looks.title))?;
    let period = match (&about.date_from, &about.date_to) {
        (Some(from), Some(to)) => format!("{from} to {to}"),
        _ => format!("As at {}", about.generated_at.get(..10).unwrap_or_default()),
    };
    for (row, text) in [
        (1, period),
        (2, format!("Branches: {}", about.branches.join(", "))),
        (
            3,
            format!(
                "Amounts in {}. Made by {}.",
                about.currency, about.generated_by
            ),
        ),
        (4, report.notes.join(" ")),
    ] {
        excel(sheet.write_string(row, 0, text))?;
    }
    let first = 6;
    let names: Vec<&str> = about.columns.iter().map(|c| c.label).collect();
    heading(sheet, &looks, first, &names)?;
    let mut row = first;
    let mut widths: Vec<usize> = names.iter().map(|n| n.chars().count() + 2).collect();
    for cells in &report.rows {
        row += 1;
        for (column, cell) in cells.iter().enumerate() {
            let width = put(sheet, &looks, row, column as u16, cell)?;
            widths[column] = widths[column].max(width);
        }
    }
    let data_end = row;
    if report.totals.iter().any(|t| *t != Cell::Unknown) {
        row += 1;
        for (column, cell) in report.totals.iter().enumerate() {
            match cell {
                Cell::Unknown if column == 0 => {
                    excel(sheet.write_string_with_format(row, 0, "Total", &looks.bold))?;
                }
                Cell::Text(text) => {
                    excel(sheet.write_string_with_format(row, column as u16, text, &looks.bold))?;
                }
                cell => {
                    put(sheet, &looks, row, column as u16, cell)?;
                }
            }
        }
    }
    for (column, width) in widths.iter().enumerate() {
        excel(sheet.set_column_width(column as u16, (*width as f64).clamp(10.0, 45.0)))?;
    }
    excel(sheet.set_freeze_panes(first + 1, 0))?;
    if data_end > first && !names.is_empty() {
        excel(sheet.autofilter(first, 0, data_end, names.len() as u16 - 1))?;
    }
    excel(book.save(path))
}

/// Writes one value and answers how wide it is.
fn put(sheet: &mut Worksheet, looks: &Looks, row: u32, column: u16, cell: &Cell) -> Result<usize> {
    match cell {
        Cell::Text(text) => {
            if text.len() == 10 && text.as_bytes()[4] == b'-' {
                when(sheet, looks, row, column, text)?;
            } else {
                excel(sheet.write_string(row, column, text))?;
            }
            Ok(text.chars().count() + 2)
        }
        Cell::Money(minor) => {
            money(sheet, looks, row, column, *minor)?;
            Ok(minor.to_string().len() + 5)
        }
        Cell::Quantity(value, scale) => {
            quantity(sheet, looks, row, column, *value, *scale)?;
            Ok(value.to_string().len() + 4)
        }
        Cell::Count(value) => {
            quantity(sheet, looks, row, column, *value, 0)?;
            Ok(value.to_string().len() + 4)
        }
        Cell::Unknown => Ok(0),
    }
}

/// An empty list to fill in, with a second sheet that explains each column.
pub fn write_template(kind: ImportKind, path: &Path) -> Result<()> {
    let looks = Looks::new();
    let mut book = Workbook::new();
    book.set_properties(&about_file(kind.title()));
    let columns = kind.columns();
    let names: Vec<String> = columns
        .iter()
        .map(|c| format!("{}{}", c.name, if c.required { " *" } else { "" }))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();

    let sheet = book.add_worksheet();
    excel(sheet.set_name(kind.title()))?;
    for (index, column) in columns.iter().enumerate() {
        // Excel would drop the zero of 0712 and of a code such as 0045.
        let as_text = ["Code", "Phone", "Barcode", "Pack barcode", "Owed since"];
        if as_text.contains(&column.name) {
            excel(sheet.set_column_format(index as u16, &looks.text))?;
        }
        let width = (column.name.len() + 6).max(column.example.len() + 2);
        excel(sheet.set_column_width(index as u16, width as f64))?;
    }
    heading(sheet, &looks, 0, &names)?;
    excel(sheet.set_freeze_panes(1, 0))?;

    let sheet = book.add_worksheet();
    excel(sheet.set_name("How to fill it in"))?;
    excel(sheet.write_string_with_format(
        0,
        0,
        format!("{}: one row for each", kind.title()),
        &looks.title,
    ))?;
    excel(sheet.write_string(
        1,
        0,
        "Columns with * are needed. Leave the others empty if you do not know. Amounts are in shillings.",
    ))?;
    heading(sheet, &looks, 3, &["Column", "What to write", "Example"])?;
    for (index, column) in columns.iter().enumerate() {
        let row = 4 + index as u32;
        excel(sheet.write_string_with_format(row, 0, names[index], &looks.bold))?;
        excel(sheet.write_string_with_format(row, 1, column.help, &looks.wrap))?;
        excel(sheet.write_string_with_format(row, 2, column.example, &looks.text))?;
    }
    for (column, width) in [(0, 20.0), (1, 78.0), (2, 28.0)] {
        excel(sheet.set_column_width(column, width))?;
    }
    excel(book.save(path))
}
