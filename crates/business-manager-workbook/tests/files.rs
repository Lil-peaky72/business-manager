//! Real Excel files: written by the program, and read back by another library.

#[path = "../../business-manager-operations/tests/common/mod.rs"]
mod common;
#[path = "../../business-manager-operations/tests/common/firm.rs"]
mod firm;

use business_manager_operations::import::{self, ImportKind, ImportOptions};
use business_manager_operations::reports::{self, ReportKind, ReportRequest};
use business_manager_operations::{OpsError, context, customers};
use business_manager_workbook::{read_rows, write_records, write_report, write_template};
use calamine::{Data, Reader, Xlsx, open_workbook};
use common::*;
use firm::firm;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

fn sheet(path: &std::path::Path, name: &str) -> Vec<Vec<Data>> {
    let mut book: Xlsx<_> = open_workbook(path).unwrap();
    let range = book.worksheet_range(name).unwrap();
    range.rows().map(<[Data]>::to_vec).collect()
}

#[test]
fn all_records_are_readable_by_a_person() {
    let mut f = firm();
    f.trade();
    let owner = f.owner.clone();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("records.xlsx");
    let done = write_records(&f.w.db, &owner, &path).unwrap();
    assert_eq!(done.sheets, 23);
    // Nothing unencrypted is left beside the file.
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);

    let mut book: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(book.sheet_names().len(), 24);
    let about = book.worksheet_range("About").unwrap();
    assert!(
        about
            .get_value((2, 0))
            .unwrap()
            .to_string()
            .contains("not locked")
    );

    // Names, dates and shillings, not ids and cents.
    let sales = sheet(&path, "Sales");
    let count = f.w.count("SELECT count(*) FROM sale WHERE status='posted'");
    assert!(count > 0);
    assert_eq!(sales.len() as i64, count + 1);
    let total: f64 = sales[1..]
        .iter()
        .map(|row| match &row[6] {
            Data::Float(v) => *v,
            Data::Int(v) => *v as f64,
            other => panic!("{other:?}"),
        })
        .sum();
    let expected =
        f.w.count("SELECT sum(total_minor) FROM sale WHERE status='posted'");
    assert_eq!(total * 100.0, expected as f64);
    assert!(
        matches!(sales[1][1], Data::DateTime(_)),
        "{:?}",
        sales[1][1]
    );
    let sold = sheet(&path, "Products sold");
    assert!(matches!(sold[1][4], Data::Float(_)), "{:?}", sold[1][4]);
    let id: String =
        f.w.db
            .read(|c| c.query_row("SELECT id FROM sale LIMIT 1", [], |r| r.get(0)))
            .unwrap();
    for name in book.sheet_names() {
        for row in sheet(&path, &name) {
            assert!(!row.iter().any(|c| c.to_string().contains(&id)), "{name}");
        }
    }
    for name in [
        "Products",
        "Customers",
        "Deliveries",
        "Supplier invoices",
        "Money movements",
        "History",
    ] {
        assert!(sheet(&path, name).len() > 1, "{name} is empty");
    }
    let seller = f.w.staff("s", "Sales Person", None);
    assert!(matches!(
        write_records(&f.w.db, &seller, &path),
        Err(OpsError::Denied { .. })
    ));

    // Every report opens in Excel with the figures of the screen.
    let today = context::my_permissions(&f.w.db, &owner).unwrap().today;
    for kind in reports::ALL_REPORTS {
        let dates = (!kind.is_as_at_now()).then(|| today.clone());
        let request = ReportRequest {
            kind,
            date_from: dates.clone(),
            date_to: dates,
            branch_id: None,
        };
        let table = reports::export_table(&mut f.w.db, &owner, &request).unwrap();
        let path = folder.path().join(format!("{kind:?}.xlsx"));
        write_report(&table, &path).unwrap();
        let mut book: Xlsx<_> = open_workbook(&path).unwrap();
        let range = book.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(
            range.get_value((0, 0)).unwrap().to_string(),
            table.report.title
        );
        assert!(range.height() >= table.rows.len() + 7, "{kind:?}");
        if kind == ReportKind::CustomerBalances {
            assert!(!table.rows.is_empty());
        }
    }
}

#[test]
fn a_list_typed_in_excel_comes_in() {
    let mut w = world();
    let owner = w.owner.clone();
    let branch = w.main_branch();
    let folder = tempfile::tempdir().unwrap();

    // The example file has every column, and asks for rows.
    for kind in [
        ImportKind::Products,
        ImportKind::Customers,
        ImportKind::Suppliers,
    ] {
        let path = folder.path().join("example.xlsx");
        write_template(kind, &path).unwrap();
        let rows = read_rows(&path, kind).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1.len(), kind.columns().len());
        let options = ImportOptions {
            kind,
            location_id: None,
            branch_id: None,
        };
        let empty = import::import(&mut w.db, &owner, &options, &rows, false);
        assert!(
            matches!(&empty, Err(OpsError::Invalid { message, .. }) if message.contains("no rows")),
            "{empty:?}"
        );
    }

    // As people type it: numbers for phones, real dates, an empty row.
    let path = folder.path().join("customers.xlsx");
    let mut book = Workbook::new();
    let list = book.add_worksheet();
    for (column, name) in ["Name", "Phone", "Owes now", "Owed since"]
        .iter()
        .enumerate()
    {
        list.write(0, column as u16, *name).unwrap();
    }
    list.write_string(1, 0, "=1+1 Shop").unwrap();
    list.write(1, 1, 712_000_111).unwrap();
    list.write(1, 2, 120_000.5).unwrap();
    let day = ExcelDateTime::from_ymd(2026, 11, 30).unwrap();
    list.write_datetime_with_format(1, 3, &day, &Format::new().set_num_format("dd/mm/yyyy"))
        .unwrap();
    list.write(3, 0, "Juma").unwrap();
    book.save(&path).unwrap();
    let rows = read_rows(&path, ImportKind::Customers).unwrap();
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2, 4]);
    let options = ImportOptions {
        kind: ImportKind::Customers,
        location_id: None,
        branch_id: Some(branch),
    };
    assert!(
        import::import(&mut w.db, &owner, &options, &rows, true)
            .unwrap()
            .done
    );
    let items = customers::list_customers(&w.db, &owner, &Default::default())
        .unwrap()
        .items;
    assert_eq!(
        (
            items[0].name.as_str(),
            items[0].phone.as_str(),
            items[0].owed.as_str()
        ),
        ("=1+1 Shop", "0712000111", "120,000.50")
    );
    // And out again as plain text, never as a formula.
    let out = folder.path().join("out.xlsx");
    write_records(&w.db, &owner, &out).unwrap();
    assert_eq!(
        sheet(&out, "Customers")[1][0],
        Data::String("=1+1 Shop".into())
    );
    let mut book: Xlsx<_> = open_workbook(&out).unwrap();
    assert!(book.worksheet_formula("Customers").unwrap().is_empty());

    // Something else with an Excel name is refused politely.
    let fake = folder.path().join("fake.xlsx");
    std::fs::write(&fake, b"not a workbook").unwrap();
    assert!(matches!(
        read_rows(&fake, ImportKind::Customers),
        Err(OpsError::Invalid { field: "file", .. })
    ));
}
