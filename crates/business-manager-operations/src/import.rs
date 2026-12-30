//! Bringing in a list that a business already has: products, customers or
//! suppliers from a spreadsheet.
//!
//! The rows go through the same services as the entry forms, so every rule,
//! permission and audit event is the same. A file is taken whole or not at all.
//! A record that is already here is left as it is, so a file can be used again
//! after more rows were added to it.

use std::collections::HashSet;

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{MAX_SCALE, format_money, parse_money};
use crate::catalog::{self, CategoryInput, ProductInput, ProductUnitInput, UnitInput};
use crate::context::{self, Scope, Session};
use crate::customers::{self, CustomerInput, OpeningInput};
use crate::payables::{self, SupplierOpeningInput};
use crate::pricing::{self, PriceInput};
use crate::stock::{self, DocumentInput, DocumentType, LineInput};
use crate::suppliers::{self, SupplierInput};
use crate::{OpsError, Result};

pub const MAX_ROWS: usize = 5000;
/// More mistakes than this say the file is not what was expected.
const MAX_PROBLEMS: usize = 100;
const LINES_PER_DOCUMENT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    Products,
    Customers,
    Suppliers,
}

/// A column of the file: its name, other names people use, and what goes in it.
pub struct Column {
    pub name: &'static str,
    also: &'static [&'static str],
    pub required: bool,
    pub help: &'static str,
    pub example: &'static str,
}

const fn column(
    name: &'static str,
    also: &'static [&'static str],
    required: bool,
    help: &'static str,
    example: &'static str,
) -> Column {
    Column {
        name,
        also,
        required,
        help,
        example,
    }
}

const PRODUCTS: [Column; 15] = [
    column(
        "Code",
        &["sku", "item code", "product code"],
        true,
        "Your own short code. Each product needs a different one.",
        "SUG-50",
    ),
    column(
        "Name",
        &["product", "product name", "item", "description"],
        true,
        "The name staff look for.",
        "Sugar 50 kg",
    ),
    column(
        "Category",
        &["group"],
        false,
        "Added if it is new. Use Food / Sugar for a category inside another.",
        "Food / Sugar",
    ),
    column(
        "Unit",
        &["base unit", "uom", "smallest unit"],
        true,
        "The smallest unit you sell. Added if it is new.",
        "Bag",
    ),
    column(
        "Decimals",
        &["quantity decimals"],
        false,
        "0 for whole units. 3 lets you sell 1.250 kg.",
        "0",
    ),
    column(
        "Selling price",
        &["price", "unit price", "sale price"],
        false,
        "For one unit.",
        "145000",
    ),
    column(
        "Barcode",
        &["bar code", "ean"],
        false,
        "Of one unit.",
        "6001234567890",
    ),
    column(
        "Reorder at",
        &["reorder level", "minimum stock"],
        false,
        "Buy again when stock falls to this.",
        "10",
    ),
    column(
        "Stock now",
        &["quantity", "opening stock", "stock", "qty"],
        false,
        "How many units you have today. Choose the location when you import.",
        "40",
    ),
    column(
        "Cost per unit",
        &["cost", "cost price", "buying price", "unit cost"],
        false,
        "What one unit cost you, for profit reports.",
        "132000",
    ),
    column(
        "Pack",
        &["big unit", "pack unit"],
        false,
        "A larger unit you also sell, such as a carton.",
        "Pallet",
    ),
    column(
        "Units in pack",
        &["pack size", "quantity in pack"],
        false,
        "How many units one pack holds.",
        "20",
    ),
    column(
        "Pack price",
        &["price per pack"],
        false,
        "For one pack.",
        "2850000",
    ),
    column("Pack barcode", &[], false, "Of the pack.", ""),
    column(
        "Note",
        &["notes", "details"],
        false,
        "Anything else about it.",
        "",
    ),
];
const CUSTOMERS: [Column; 6] = [
    column(
        "Name",
        &["customer", "customer name"],
        true,
        "The person or shop.",
        "Mama Asha Shop",
    ),
    column(
        "Phone",
        &["phone number", "mobile", "tel"],
        false,
        "Write it with a leading zero or +255.",
        "0712 000 000",
    ),
    column(
        "Credit limit",
        &["limit"],
        false,
        "The most they may owe. Leave empty if they may not buy on credit.",
        "500000",
    ),
    column(
        "Owes now",
        &["balance", "debt", "opening balance", "owes"],
        false,
        "What they already owe you today.",
        "120000",
    ),
    column(
        "Owed since",
        &["debt date", "since"],
        false,
        "Since when. Leave empty for today.",
        "2026-11-30",
    ),
    column("Note", &["notes"], false, "Anything else about them.", ""),
];
const SUPPLIERS: [Column; 9] = [
    column(
        "Name",
        &["supplier", "supplier name"],
        true,
        "The company or person.",
        "Kilimo Distributors",
    ),
    column(
        "Phone",
        &["phone number", "mobile", "tel"],
        false,
        "Write it with a leading zero or +255.",
        "0754 000 000",
    ),
    column("Email", &["e-mail"], false, "", "orders@example.com"),
    column("Address", &["location"], false, "", "Dodoma"),
    column("Tax number", &["tin"], false, "", ""),
    column(
        "Days to pay",
        &["payment terms", "terms"],
        false,
        "Days you have before a bill is due.",
        "30",
    ),
    column(
        "We owe",
        &["balance", "debt", "opening balance", "owes"],
        false,
        "What you already owe them today.",
        "900000",
    ),
    column(
        "Owed since",
        &["debt date", "since"],
        false,
        "Since when. Leave empty for today.",
        "2026-12-01",
    ),
    column("Note", &["notes"], false, "Anything else about them.", ""),
];

impl ImportKind {
    pub fn columns(self) -> &'static [Column] {
        match self {
            Self::Products => &PRODUCTS,
            Self::Customers => &CUSTOMERS,
            Self::Suppliers => &SUPPLIERS,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Products => "Products",
            Self::Customers => "Customers",
            Self::Suppliers => "Suppliers",
        }
    }
}

/// The filled cells of a sheet as text, with the row number people see.
pub type Rows = Vec<(u32, Vec<String>)>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportOptions {
    pub kind: ImportKind,
    /// Where the stock in the file is now. Needed when the file has any.
    pub location_id: Option<String>,
    /// The branch that is owed, or that owes. Needed when the file has debts.
    pub branch_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// As numbered in the file.
    pub row: u32,
    pub column: Option<&'static str>,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub rows: usize,
    pub added: usize,
    /// Already here, and left as they were.
    pub skipped: usize,
    pub new_categories: usize,
    pub new_units: usize,
    pub prices: usize,
    pub stock_lines: usize,
    pub debts: usize,
    pub debts_total: Option<String>,
    /// Columns of the file that were not used.
    pub ignored_columns: Vec<String>,
    /// Nothing is written while there is any.
    pub problems: Vec<Problem>,
    /// Whether the records were written.
    pub done: bool,
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['*', ':'])
        .trim()
        .to_lowercase()
}

/// `31/12/2026` and `31-12-2026` as people here write them, or a date that is
/// already `2026-12-31`.
fn iso_date(text: &str) -> String {
    let parts: Vec<&str> = text.split(['/', '-', '.']).map(str::trim).collect();
    match parts[..] {
        [day, month, year] if year.len() == 4 && day.len() <= 2 && month.len() <= 2 => {
            format!("{year}-{month:0>2}-{day:0>2}")
        }
        _ => text.to_owned(),
    }
}

/// A spreadsheet drops the zero of 0712 000 000 when it takes it for a number.
fn phone(text: String) -> String {
    let digits = text.chars().all(|c| c.is_ascii_digit());
    if digits && text.len() == 9 && text.starts_with(['2', '6', '7']) {
        format!("0{text}")
    } else if digits && text.len() == 12 && text.starts_with("255") {
        format!("+{text}")
    } else {
        text
    }
}

/// One row, read by column name.
struct Line<'a> {
    cells: &'a [String],
    places: &'a [Option<usize>],
    columns: &'static [Column],
}

impl Line<'_> {
    fn get(&self, name: &str) -> Option<String> {
        let index = self.columns.iter().position(|c| c.name == name)?;
        let value = self.cells.get(self.places[index]?)?.trim();
        (!value.is_empty()).then(|| value.to_owned())
    }
}

/// Says which column a refused field came from.
fn column_of(kind: ImportKind, field: &str) -> Option<&'static str> {
    let name = match (kind, field) {
        (ImportKind::Products, "sku") => "Code",
        (_, "name") => "Name",
        (ImportKind::Products, "qtyScale" | "decimals") => "Decimals",
        (_, "unitPrice") => "Selling price",
        (_, "packPrice") => "Pack price",
        (_, "barcode") => "Barcode",
        (_, "packBarcode") => "Pack barcode",
        (_, "reorderLevel") => "Reorder at",
        (_, "quantity") => "Stock now",
        (_, "unitCost") => "Cost per unit",
        (_, "factorNum" | "factorDen") => "Units in pack",
        (_, "parentId" | "category") => "Category",
        (_, "unit" | "symbol") => "Unit",
        (_, "phone") => "Phone",
        (_, "email") => "Email",
        (_, "address") => "Address",
        (_, "taxNumber") => "Tax number",
        (_, "paymentTermsDays") => "Days to pay",
        (_, "creditLimit") => "Credit limit",
        (ImportKind::Customers, "amount") => "Owes now",
        (ImportKind::Suppliers, "amount") => "We owe",
        (_, "owedSince") => "Owed since",
        (_, "note" | "description") => "Note",
        _ => return None,
    };
    Some(name)
}

/// The same refusal under another field name.
fn as_field<T>(result: Result<T>, field: &'static str) -> Result<T> {
    result.map_err(|error| match error {
        OpsError::Invalid { message, .. } => OpsError::invalid(field, message),
        other => other,
    })
}

struct Import<'s, 'c> {
    session: &'s Session<'c>,
    options: &'s ImportOptions,
    result: ImportResult,
    seen: HashSet<String>,
    debts: i64,
    stock: Vec<LineInput>,
}

impl Import<'_, '_> {
    /// Whether the record is new; one that is here already is counted and left.
    fn is_new(&mut self, exists: bool, mark: String) -> Result<bool> {
        if !self.seen.insert(mark) {
            return Err(OpsError::invalid(
                "name",
                "This row is in the file twice. Remove one of them.",
            ));
        }
        if exists {
            self.result.skipped += 1;
        } else {
            self.result.added += 1;
        }
        Ok(!exists)
    }

    fn unit(&mut self, name: &str) -> Result<String> {
        let found: Option<String> = self
            .session
            .connection()
            .query_row(
                "SELECT id FROM unit WHERE business_id=?1 AND (lower(name)=lower(?2) OR lower(symbol)=lower(?2))
                 ORDER BY lower(name)=lower(?2) DESC LIMIT 1",
                params![self.session.business_id, name],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = found {
            return Ok(id);
        }
        self.result.new_units += 1;
        Ok(as_field(
            catalog::insert_unit(
                self.session,
                &UnitInput {
                    name: name.to_owned(),
                    symbol: name.chars().take(12).collect(),
                },
            ),
            "unit",
        )?
        .id)
    }

    /// `Food / Sugar` is Sugar inside Food.
    fn category(&mut self, path: &str) -> Result<Option<String>> {
        let mut parent: Option<String> = None;
        for name in path.split('/').map(str::trim).filter(|n| !n.is_empty()) {
            let found: Option<String> = self
                .session
                .connection()
                .query_row(
                    "SELECT id FROM category WHERE business_id=?1 AND parent_id IS ?2 AND lower(name)=lower(?3)",
                    params![self.session.business_id, parent, name],
                    |row| row.get(0),
                )
                .optional()?;
            parent = Some(match found {
                Some(id) => id,
                None => {
                    self.result.new_categories += 1;
                    as_field(
                        catalog::insert_category(
                            self.session,
                            &CategoryInput {
                                name: name.to_owned(),
                                parent_id: parent,
                            },
                        ),
                        "category",
                    )?
                    .id
                }
            });
        }
        Ok(parent)
    }

    fn price(&mut self, unit: &str, price: Option<String>, field: &'static str) -> Result<()> {
        let Some(price) = price else {
            return Ok(());
        };
        self.session.require("price.update", Scope::Business)?;
        as_field(
            pricing::apply_price(
                self.session,
                &PriceInput {
                    product_unit_id: unit.to_owned(),
                    min_quantity: None,
                    unit_price: price,
                    valid_from: self.session.today.clone(),
                    valid_to: None,
                },
            ),
            field,
        )?;
        self.result.prices += 1;
        Ok(())
    }

    fn product(&mut self, line: &Line<'_>) -> Result<()> {
        let sku = line.get("Code").unwrap_or_default();
        let exists: bool = self.session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM product WHERE business_id=?1 AND lower(sku)=lower(?2))",
            params![self.session.business_id, sku],
            |row| row.get(0),
        )?;
        if !sku.is_empty() && !self.is_new(exists, sku.to_lowercase())? {
            return Ok(());
        }
        let unit = line
            .get("Unit")
            .ok_or_else(|| OpsError::invalid("unit", "Unit is required."))?;
        let decimals = |name: &str| {
            line.get(name)
                .and_then(|v| Some(v.split_once('.')?.1.trim().len() as u32))
                .unwrap_or(0)
        };
        let qty_scale = match line.get("Decimals") {
            Some(text) => text
                .parse::<u32>()
                .ok()
                .filter(|scale| *scale <= MAX_SCALE)
                .ok_or_else(|| {
                    OpsError::invalid("decimals", "Write a whole number from 0 to 6.")
                })?,
            // Enough for what the file itself holds.
            None => decimals("Stock now")
                .max(decimals("Reorder at"))
                .min(MAX_SCALE),
        };
        let category_id = match line.get("Category") {
            Some(path) => self.category(&path)?,
            None => None,
        };
        let base_unit_id = self.unit(&unit)?;
        let product = catalog::insert_product(
            self.session,
            &ProductInput {
                sku,
                name: line.get("Name").unwrap_or_default(),
                description: line.get("Note"),
                category_id,
                base_unit_id,
                qty_scale,
                reorder_level: line.get("Reorder at"),
                barcode: line.get("Barcode"),
            },
        )?;
        let base = product
            .units
            .iter()
            .find(|u| u.is_base)
            .ok_or(OpsError::NotFound("product unit"))?
            .id
            .clone();
        self.price(&base, line.get("Selling price"), "unitPrice")?;

        let pack_fields = [
            line.get("Units in pack"),
            line.get("Pack price"),
            line.get("Pack barcode"),
        ];
        match line.get("Pack") {
            None if pack_fields.iter().any(Option::is_some) => {
                return Err(OpsError::invalid(
                    "factorNum",
                    "Name the pack in the Pack column as well, such as Carton.",
                ));
            }
            None => {}
            Some(pack) => {
                let [size, price, barcode] = pack_fields;
                let size = size
                    .and_then(|s| s.parse::<i64>().ok())
                    .filter(|s| *s > 1)
                    .ok_or_else(|| {
                        OpsError::invalid(
                            "factorNum",
                            "Write how many units one pack holds, as a whole number above 1.",
                        )
                    })?;
                let pack_unit = self.unit(&pack)?;
                let has_barcode = barcode.is_some();
                let added = catalog::insert_product_unit(
                    self.session,
                    &product.product.id,
                    &ProductUnitInput {
                        unit_id: pack_unit.clone(),
                        factor_num: size,
                        factor_den: 1,
                        for_sale: true,
                        for_purchase: true,
                        barcode,
                    },
                );
                let added = if has_barcode {
                    added.map_err(|error| match error {
                        OpsError::Invalid {
                            field: "barcode",
                            message,
                        } => OpsError::invalid("packBarcode", message),
                        other => other,
                    })?
                } else {
                    added?
                };
                let id = added
                    .units
                    .iter()
                    .find(|u| u.unit_id == pack_unit)
                    .ok_or(OpsError::NotFound("product unit"))?
                    .id
                    .clone();
                self.price(&id, price, "packPrice")?;
            }
        }

        if let Some(quantity) = line.get("Stock now") {
            let base_quantity = as_field(
                crate::amounts::to_base(&quantity, 1, 1, qty_scale, "quantity"),
                "quantity",
            )?;
            if base_quantity > 0 {
                if let Some(cost) = line.get("Cost per unit") {
                    parse_money(&cost, &self.session.currency, "unitCost")?;
                }
                self.stock.push(LineInput {
                    product_unit_id: base,
                    quantity,
                    unit_cost: line.get("Cost per unit"),
                    direction: None,
                });
                self.result.stock_lines += 1;
            }
        }
        Ok(())
    }

    fn branch(&self) -> Result<&str> {
        self.options
            .branch_id
            .as_deref()
            .filter(|b| !b.is_empty())
            .ok_or_else(|| {
                OpsError::invalid("branchId", "Choose the branch these debts belong to.")
            })
    }

    /// The amount owed and since when, if the row has any.
    fn debt(&mut self, line: &Line<'_>, name: &str) -> Result<Option<(String, String)>> {
        let Some(amount) = line.get(name) else {
            return Ok(None);
        };
        let minor = parse_money(&amount, &self.session.currency, "amount")?;
        if minor == 0 {
            return Ok(None);
        }
        self.debts = self
            .debts
            .checked_add(minor)
            .ok_or_else(|| OpsError::invalid("amount", "These debts are too large together."))?;
        self.result.debts += 1;
        let since = line
            .get("Owed since")
            .map(|date| iso_date(&date))
            .unwrap_or_else(|| self.session.today.clone());
        Ok(Some((amount, since)))
    }

    fn customer(&mut self, line: &Line<'_>) -> Result<()> {
        let name = line.get("Name").unwrap_or_default();
        let phone = phone(line.get("Phone").unwrap_or_default());
        let exists: bool = self.session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM customer WHERE business_id=?1 AND lower(name)=lower(?2) AND phone=?3)",
            params![self.session.business_id, name, phone],
            |row| row.get(0),
        )?;
        if !name.is_empty() && !self.is_new(exists, format!("{}\n{phone}", name.to_lowercase()))? {
            return Ok(());
        }
        let customer = customers::insert_customer(
            self.session,
            &CustomerInput {
                name,
                phone: Some(phone),
                note: line.get("Note"),
            },
        )?;
        if let Some(limit) = line.get("Credit limit") {
            customers::set_credit(
                self.session,
                &customer.id,
                customer.version,
                true,
                Some(&limit),
            )?;
        }
        if let Some((amount, owed_since)) = self.debt(line, "Owes now")? {
            self.session
                .require("customer.credit.configure", Scope::Business)?;
            customers::insert_opening(
                self.session,
                &OpeningInput {
                    customer_id: customer.id,
                    branch_id: self.branch()?.to_owned(),
                    amount,
                    owed_since,
                    note: None,
                },
            )?;
        }
        Ok(())
    }

    fn supplier(&mut self, line: &Line<'_>) -> Result<()> {
        let name = line.get("Name").unwrap_or_default();
        let phone = phone(line.get("Phone").unwrap_or_default());
        let exists: bool = self.session.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM supplier WHERE business_id=?1 AND lower(name)=lower(?2) AND phone=?3)",
            params![self.session.business_id, name, phone],
            |row| row.get(0),
        )?;
        if !name.is_empty() && !self.is_new(exists, format!("{}\n{phone}", name.to_lowercase()))? {
            return Ok(());
        }
        let payment_terms_days = line
            .get("Days to pay")
            .map(|days| {
                days.parse::<i64>().map_err(|_| {
                    OpsError::invalid("paymentTermsDays", "Write a whole number of days.")
                })
            })
            .transpose()?;
        let supplier = suppliers::save(
            self.session,
            None,
            &SupplierInput {
                name,
                phone: Some(phone),
                email: line.get("Email"),
                address: line.get("Address"),
                tax_number: line.get("Tax number"),
                payment_details: None,
                payment_terms_days,
                note: line.get("Note"),
            },
        )?;
        if let Some((amount, owed_since)) = self.debt(line, "We owe")? {
            let branch_id = self.branch()?.to_owned();
            self.session
                .require("supplier_invoice.record", Scope::Branch(&branch_id))?;
            payables::insert_opening(
                self.session,
                &SupplierOpeningInput {
                    supplier_id: supplier.id,
                    branch_id,
                    amount,
                    owed_since,
                    due_date: None,
                    note: None,
                },
            )?;
        }
        Ok(())
    }

    /// The stock of all rows as ordinary opening stock documents.
    fn post_stock(&mut self) -> Result<()> {
        if self.stock.is_empty() {
            return Ok(());
        }
        let location = self
            .options
            .location_id
            .as_deref()
            .filter(|l| !l.is_empty())
            .ok_or_else(|| OpsError::invalid("locationId", "Choose where this stock is now."))?;
        let location = stock::location_ref(self.session, location)?;
        self.session
            .require("stock.opening", Scope::Branch(&location.branch_id))?;
        for lines in self.stock.chunks(LINES_PER_DOCUMENT) {
            stock::insert_document(
                self.session,
                &DocumentInput {
                    doc_type: DocumentType::Opening,
                    location_id: location.id.clone(),
                    supplier_name: None,
                    reference: Some("Imported from a file".to_owned()),
                    reason: None,
                    lines: lines.to_vec(),
                    post_now: false,
                    counted_as_of: None,
                },
                &location,
            )?;
        }
        Ok(())
    }
}

/// Finds the columns by the names in the first row.
fn read_header(kind: ImportKind, header: &[String]) -> Result<(Vec<Option<usize>>, Vec<String>)> {
    let names: Vec<String> = header.iter().map(|h| normal(h)).collect();
    let mut used = HashSet::new();
    let mut places = Vec::new();
    for exact in [true, false] {
        for (index, column) in kind.columns().iter().enumerate() {
            if exact {
                places.push(None);
            }
            if places[index].is_some() {
                continue;
            }
            let found = names.iter().position(|name| {
                if exact {
                    *name == column.name.to_lowercase()
                } else {
                    column.also.contains(&name.as_str())
                }
            });
            if let Some(place) = found.filter(|place| used.insert(*place)) {
                places[index] = Some(place);
            }
        }
    }
    let missing: Vec<&str> = kind
        .columns()
        .iter()
        .zip(&places)
        .filter(|(column, place)| column.required && place.is_none())
        .map(|(column, _)| column.name)
        .collect();
    if !missing.is_empty() {
        return Err(OpsError::invalid(
            "file",
            format!(
                "The first row of the file must name the columns. Missing: {}. Download the example file to see how it looks.",
                missing.join(", ")
            ),
        ));
    }
    let ignored = header
        .iter()
        .enumerate()
        .filter(|(place, name)| !used.contains(place) && !name.trim().is_empty())
        .map(|(_, name)| name.trim().chars().take(60).collect())
        .collect();
    Ok((places, ignored))
}

/// Tries the whole file and writes it only if `commit` is set and nothing is
/// wrong. Without `commit` it says what would happen.
pub fn import(
    db: &mut Database,
    actor: &Actor,
    options: &ImportOptions,
    rows: &Rows,
    commit: bool,
) -> Result<ImportResult> {
    let Some(((_, header), rows)) = rows.split_first() else {
        return Err(OpsError::invalid("file", "The file is empty."));
    };
    let (places, ignored_columns) = read_header(options.kind, header)?;
    if rows.is_empty() {
        return Err(OpsError::invalid(
            "file",
            "The file has column names but no rows under them.",
        ));
    }
    if rows.len() > MAX_ROWS {
        return Err(OpsError::invalid(
            "file",
            format!("A file can have at most {MAX_ROWS} rows. Split it into smaller files."),
        ));
    }
    let mut outcome = None;
    let result = context::write(db, actor, "Import a file", |session| {
        match options.kind {
            ImportKind::Products => session.require("product.create", Scope::Business)?,
            ImportKind::Customers => session.require("customer.create", Scope::Any)?,
            ImportKind::Suppliers => session.require("supplier.manage", Scope::Business)?,
        }
        let mut import = Import {
            session,
            options,
            result: ImportResult {
                rows: rows.len(),
                ignored_columns,
                ..ImportResult::default()
            },
            seen: HashSet::new(),
            debts: 0,
            stock: Vec::new(),
        };
        for (number, cells) in rows {
            let line = Line {
                cells,
                places: &places,
                columns: options.kind.columns(),
            };
            session.connection().execute_batch("SAVEPOINT one_row")?;
            let before = (import.result.clone(), import.debts, import.stock.len());
            let done = match options.kind {
                ImportKind::Products => import.product(&line),
                ImportKind::Customers => import.customer(&line),
                ImportKind::Suppliers => import.supplier(&line),
            };
            match done {
                Ok(()) => session.connection().execute_batch("RELEASE one_row")?,
                // A missing permission or a choice on the form is not a mistake in one row.
                Err(error @ (OpsError::Denied { .. } | OpsError::Storage(_))) => return Err(error),
                Err(OpsError::Invalid {
                    field: field @ ("branchId" | "locationId"),
                    message,
                }) => return Err(OpsError::invalid(field, message)),
                Err(error) => {
                    session
                        .connection()
                        .execute_batch("ROLLBACK TO one_row; RELEASE one_row")?;
                    (import.result, import.debts) = (before.0, before.1);
                    import.stock.truncate(before.2);
                    import.result.problems.push(Problem {
                        row: *number,
                        column: match &error {
                            OpsError::Invalid { field, .. } => column_of(options.kind, field),
                            _ => None,
                        },
                        message: match error {
                            OpsError::Invalid { message, .. } => message,
                            other => other.to_string(),
                        },
                    });
                    if import.result.problems.len() == MAX_PROBLEMS {
                        break;
                    }
                }
            }
        }
        if import.result.problems.is_empty() {
            import.post_stock()?;
        }
        if import.debts > 0 {
            import.result.debts_total = Some(format_money(import.debts, &session.currency)?);
        }
        let mut result = import.result;
        result.done = commit && result.problems.is_empty();
        if result.done {
            session.audit(
                "import.completed",
                "business",
                Some(&session.business_id),
                None,
                None,
                None,
                Some(json!({"what": options.kind.title(), "rows": result.rows, "added": result.added,
                    "alreadyHere": result.skipped, "stockLines": result.stock_lines, "debts": result.debts_total})),
            )?;
        }
        let done = result.done;
        outcome = Some(result);
        if done {
            Ok(())
        } else {
            // Undoes everything that was tried.
            Err(OpsError::conflict("not written"))
        }
    });
    match (outcome, result) {
        (Some(result), Ok(())) => Ok(result),
        (Some(result), Err(OpsError::Conflict(_))) if !result.done => Ok(result),
        (_, Err(error)) => Err(error),
        (None, Ok(())) => Err(OpsError::Storage("the import gave no result".to_owned())),
    }
}
