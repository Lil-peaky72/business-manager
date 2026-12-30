//! Categories, units, products and the units each product is handled in.

use std::collections::HashMap;

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::amounts::{self, MAX_FACTOR, MAX_SCALE};
use crate::context::{self, Scope, Session, check_version, new_id, text};
use crate::{OpsError, Result};

pub const MAX_CATEGORY_DEPTH: i64 = 5;
const MAX_PAGE: u32 = 1000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub is_active: bool,
    pub version: i64,
    pub path: String,
    pub depth: i64,
    pub product_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CategoryInput {
    pub name: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
    pub id: String,
    pub name: String,
    pub symbol: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitInput {
    pub name: String,
    pub symbol: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub description: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub base_unit_id: String,
    pub base_unit_name: String,
    pub base_unit_symbol: String,
    pub qty_scale: u32,
    pub is_active: bool,
    pub version: i64,
    /// Buy again when stock falls to this, in the base unit.
    pub reorder_level: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductUnit {
    pub id: String,
    pub unit_id: String,
    pub unit_name: String,
    pub symbol: String,
    pub factor_num: i64,
    pub factor_den: i64,
    pub for_sale: bool,
    pub for_purchase: bool,
    pub is_base: bool,
    /// What a scanner reads from this pack.
    pub barcode: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDetail {
    #[serde(flatten)]
    pub product: Product,
    /// True once base unit and precision can no longer change.
    pub base_locked: bool,
    pub units: Vec<ProductUnit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductPage {
    pub items: Vec<Product>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductFilter {
    pub search: Option<String>,
    /// Includes the category's descendants.
    pub category_id: Option<String>,
    /// `active`, `inactive` or anything else for all.
    pub status: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductInput {
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub category_id: Option<String>,
    pub base_unit_id: String,
    pub qty_scale: u32,
    pub reorder_level: Option<String>,
    /// For the base unit of a new product. Change it later with its unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barcode: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductUnitInput {
    pub unit_id: String,
    pub factor_num: i64,
    pub factor_den: i64,
    pub for_sale: bool,
    pub for_purchase: bool,
    #[serde(default)]
    pub barcode: Option<String>,
}

// Categories -----------------------------------------------------------------

const CATEGORY_TREE: &str = "
  WITH RECURSIVE tree(id,name,parent_id,is_active,version,path,depth,sort) AS (
    SELECT id,name,parent_id,is_active,version,name,1,lower(name)
      FROM category WHERE business_id=?1 AND parent_id IS NULL
    UNION ALL
    SELECT c.id,c.name,c.parent_id,c.is_active,c.version,t.path||' / '||c.name,t.depth+1,
           t.sort||char(1)||lower(c.name)
      FROM category c JOIN tree t ON c.parent_id=t.id
     WHERE c.business_id=?1 AND t.depth<32
  )
  SELECT id,name,parent_id,is_active,version,path,depth,
         (SELECT count(*) FROM product p WHERE p.business_id=?1 AND p.category_id=tree.id)
  FROM tree ORDER BY sort";

fn category_tree(session: &Session<'_>) -> Result<Vec<Category>> {
    let mut statement = session.connection().prepare(CATEGORY_TREE)?;
    let rows = statement.query_map([&session.business_id], |row| {
        Ok(Category {
            id: row.get(0)?,
            name: row.get(1)?,
            parent_id: row.get(2)?,
            is_active: row.get(3)?,
            version: row.get(4)?,
            path: row.get(5)?,
            depth: row.get(6)?,
            product_count: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn category(session: &Session<'_>, id: &str) -> Result<Category> {
    category_tree(session)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or(OpsError::NotFound("category"))
}

/// Checks a proposed parent: it exists, is active, is not the category itself
/// or one of its descendants, and keeps the tree within the depth limit.
fn check_parent(tree: &[Category], parent_id: &str, moving: Option<&str>) -> Result<()> {
    let by_id = |id: &str| tree.iter().find(|c| c.id == id);
    let parent = by_id(parent_id).ok_or(OpsError::NotFound("parent category"))?;
    if !parent.is_active {
        return Err(OpsError::invalid(
            "parentId",
            "The parent category is inactive.",
        ));
    }
    let mut height = 1;
    if let Some(moving) = moving {
        let mut cursor = Some(parent);
        while let Some(node) = cursor {
            if node.id == moving {
                return Err(OpsError::invalid(
                    "parentId",
                    "A category cannot sit inside itself or one of its own subcategories.",
                ));
            }
            cursor = node.parent_id.as_deref().and_then(by_id);
        }
        let base = by_id(moving).map_or(0, |c| c.depth);
        for node in tree {
            let mut ancestor = node.parent_id.as_deref();
            while let Some(id) = ancestor {
                if id == moving {
                    height = height.max(node.depth - base + 1);
                    break;
                }
                ancestor = by_id(id).and_then(|c| c.parent_id.as_deref());
            }
        }
    }
    if parent.depth + height > MAX_CATEGORY_DEPTH {
        return Err(OpsError::invalid(
            "parentId",
            format!("Categories can be nested at most {MAX_CATEGORY_DEPTH} levels."),
        ));
    }
    Ok(())
}

fn check_category_name(
    session: &Session<'_>,
    name: &str,
    parent_id: Option<&str>,
    except: Option<&str>,
) -> Result<()> {
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM category WHERE business_id=?1 AND parent_id IS ?2
         AND lower(name)=lower(?3) AND id IS NOT ?4)",
        params![session.business_id, parent_id, name, except],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict(
            "A category with this name already exists at this level.",
        ));
    }
    Ok(())
}

pub fn list_categories(db: &Database, actor: &Actor) -> Result<Vec<Category>> {
    context::read(db, actor, |session| {
        session.require("product.view", Scope::Any)?;
        category_tree(session)
    })
}

pub fn create_category(
    db: &mut Database,
    actor: &Actor,
    input: &CategoryInput,
) -> Result<Category> {
    context::write(db, actor, "Create category", |session| {
        insert_category(session, input)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn insert_category(session: &Session<'_>, input: &CategoryInput) -> Result<Category> {
    session.require("category.manage", Scope::Business)?;
    let name = text(&input.name, "name", "Category name", 80)?;
    let parent = input.parent_id.as_deref().filter(|p| !p.is_empty());
    if let Some(parent) = parent {
        check_parent(&category_tree(session)?, parent, None)?;
    }
    check_category_name(session, &name, parent, None)?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO category(id,business_id,name,parent_id,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,?5)",
        params![id, session.business_id, name, parent, session.now],
    )?;
    let created = category(session, &id)?;
    session.audit(
        "category.created",
        "category",
        Some(&id),
        None,
        None,
        None,
        Some(json!({"name": created.name, "path": created.path})),
    )?;
    Ok(created)
}

pub fn update_category(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    input: &CategoryInput,
) -> Result<Category> {
    context::write(db, actor, "Edit category", |session| {
        session.require("category.manage", Scope::Business)?;
        let tree = category_tree(session)?;
        let before = tree
            .iter()
            .find(|c| c.id == id)
            .ok_or(OpsError::NotFound("category"))?;
        check_version(version, before.version)?;
        let name = text(&input.name, "name", "Category name", 80)?;
        let parent = input.parent_id.as_deref().filter(|p| !p.is_empty());
        if let Some(parent) = parent
            && before.parent_id.as_deref() != Some(parent)
        {
            check_parent(&tree, parent, Some(id))?;
        }
        check_category_name(session, &name, parent, Some(id))?;
        session.connection().execute(
            "UPDATE category SET name=?3,parent_id=?4,version=version+1,updated_at=?5
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, name, parent, session.now],
        )?;
        let after = category(session, id)?;
        session.audit(
            "category.updated",
            "category",
            Some(id),
            None,
            None,
            Some(json!({"name": before.name, "path": before.path})),
            Some(json!({"name": after.name, "path": after.path})),
        )?;
        Ok(after)
    })
}

pub fn set_category_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<Category> {
    let operation = if active {
        "Reactivate category"
    } else {
        "Deactivate category"
    };
    context::write(db, actor, operation, |session| {
        session.require("category.manage", Scope::Business)?;
        let tree = category_tree(session)?;
        let before = tree
            .iter()
            .find(|c| c.id == id)
            .ok_or(OpsError::NotFound("category"))?;
        check_version(version, before.version)?;
        if before.is_active == active {
            return Ok(before.clone());
        }
        if active {
            let parent_inactive = before
                .parent_id
                .as_deref()
                .and_then(|p| tree.iter().find(|c| c.id == p))
                .is_some_and(|p| !p.is_active);
            if parent_inactive {
                return Err(OpsError::conflict("Reactivate the parent category first."));
            }
        } else {
            if tree
                .iter()
                .any(|c| c.parent_id.as_deref() == Some(id) && c.is_active)
            {
                return Err(OpsError::conflict(
                    "Deactivate or move its subcategories first.",
                ));
            }
            let in_use: bool = session.connection().query_row(
                "SELECT EXISTS(SELECT 1 FROM product WHERE business_id=?1 AND category_id=?2 AND is_active=1)",
                params![session.business_id, id],
                |row| row.get(0),
            )?;
            if in_use {
                return Err(OpsError::conflict(
                    "Active products use this category. Move them first.",
                ));
            }
        }
        session.connection().execute(
            "UPDATE category SET is_active=?3,version=version+1,updated_at=?4
             WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, active, session.now],
        )?;
        let after = category(session, id)?;
        let action = if active {
            "category.reactivated"
        } else {
            "category.deactivated"
        };
        session.audit(
            action,
            "category",
            Some(id),
            None,
            None,
            Some(json!({"active": before.is_active})),
            Some(json!({"active": active, "path": after.path})),
        )?;
        Ok(after)
    })
}

// Units ------------------------------------------------------------------------

fn unit(session: &Session<'_>, id: &str) -> Result<Unit> {
    session
        .connection()
        .query_row(
            "SELECT id,name,symbol FROM unit WHERE business_id=?1 AND id=?2",
            params![session.business_id, id],
            |row| {
                Ok(Unit {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    symbol: row.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or(OpsError::NotFound("unit"))
}

fn check_unit_name(session: &Session<'_>, name: &str, except: Option<&str>) -> Result<()> {
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM unit WHERE business_id=?1 AND lower(name)=lower(?2) AND id IS NOT ?3)",
        params![session.business_id, name, except],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict("A unit with this name already exists."));
    }
    Ok(())
}

pub fn list_units(db: &Database, actor: &Actor) -> Result<Vec<Unit>> {
    context::read(db, actor, |session| {
        session.require("product.view", Scope::Any)?;
        let mut statement = session
            .connection()
            .prepare("SELECT id,name,symbol FROM unit WHERE business_id=?1 ORDER BY lower(name)")?;
        let rows = statement.query_map([&session.business_id], |row| {
            Ok(Unit {
                id: row.get(0)?,
                name: row.get(1)?,
                symbol: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn create_unit(db: &mut Database, actor: &Actor, input: &UnitInput) -> Result<Unit> {
    context::write(db, actor, "Create unit", |session| {
        insert_unit(session, input)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn insert_unit(session: &Session<'_>, input: &UnitInput) -> Result<Unit> {
    session.require("product.update", Scope::Business)?;
    let name = text(&input.name, "name", "Unit name", 40)?;
    let symbol = text(&input.symbol, "symbol", "Symbol", 12)?;
    check_unit_name(session, &name, None)?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO unit(id,business_id,name,symbol,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5)",
        params![id, session.business_id, name, symbol, session.now],
    )?;
    session.audit(
        "unit.created",
        "unit",
        Some(&id),
        None,
        None,
        None,
        Some(json!({"name": name, "symbol": symbol})),
    )?;
    unit(session, &id)
}

/// Renames a unit. Posted records keep the name they were written with.
pub fn update_unit(db: &mut Database, actor: &Actor, id: &str, input: &UnitInput) -> Result<Unit> {
    context::write(db, actor, "Edit unit", |session| {
        session.require("product.update", Scope::Business)?;
        let before = unit(session, id)?;
        let name = text(&input.name, "name", "Unit name", 40)?;
        let symbol = text(&input.symbol, "symbol", "Symbol", 12)?;
        check_unit_name(session, &name, Some(id))?;
        session.connection().execute(
            "UPDATE unit SET name=?3,symbol=?4,updated_at=?5 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, name, symbol, session.now],
        )?;
        session.audit(
            "unit.updated",
            "unit",
            Some(id),
            None,
            None,
            Some(json!({"name": before.name, "symbol": before.symbol})),
            Some(json!({"name": name, "symbol": symbol})),
        )?;
        unit(session, id)
    })
}

// Products ---------------------------------------------------------------------

const PRODUCT_COLUMNS: &str = "
  p.id,p.sku,p.name,p.description,p.category_id,c.name,p.base_unit_id,u.name,u.symbol,
  p.qty_scale,p.is_active,p.version,p.reorder_base
  FROM product p
  JOIN unit u ON u.business_id=p.business_id AND u.id=p.base_unit_id
  LEFT JOIN category c ON c.business_id=p.business_id AND c.id=p.category_id";

fn product_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Product> {
    Ok(Product {
        id: row.get(0)?,
        sku: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        category_id: row.get(4)?,
        category_name: row.get(5)?,
        base_unit_id: row.get(6)?,
        base_unit_name: row.get(7)?,
        base_unit_symbol: row.get(8)?,
        qty_scale: row.get(9)?,
        is_active: row.get(10)?,
        version: row.get(11)?,
        reorder_level: row
            .get::<_, Option<i64>>(12)?
            .map(|level| Ok::<_, rusqlite::Error>(amounts::format_scaled(level, row.get(9)?)))
            .transpose()?,
    })
}

fn product(session: &Session<'_>, id: &str) -> Result<Product> {
    session
        .connection()
        .query_row(
            &format!("SELECT {PRODUCT_COLUMNS} WHERE p.business_id=?1 AND p.id=?2"),
            params![session.business_id, id],
            product_row,
        )
        .optional()?
        .ok_or(OpsError::NotFound("product"))
}

fn has_stock_records(session: &Session<'_>, product_id: &str) -> Result<bool> {
    Ok(session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM stock_movement WHERE business_id=?1 AND product_id=?2)
             OR EXISTS(SELECT 1 FROM stock_document_line WHERE business_id=?1 AND product_id=?2)
             OR EXISTS(SELECT 1 FROM stock_transfer_line WHERE business_id=?1 AND product_id=?2)",
        params![session.business_id, product_id],
        |row| row.get(0),
    )?)
}

/// Prices and extra units are expressed in base units, so they freeze them too.
fn base_is_locked(session: &Session<'_>, product_id: &str) -> Result<bool> {
    let dependent: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM product_unit WHERE business_id=?1 AND product_id=?2 AND is_base=0 AND is_active=1)
             OR EXISTS(SELECT 1 FROM price r JOIN product_unit x ON x.business_id=r.business_id AND x.id=r.product_unit_id
                       WHERE x.business_id=?1 AND x.product_id=?2)",
        params![session.business_id, product_id],
        |row| row.get(0),
    )?;
    Ok(dependent || has_stock_records(session, product_id)?)
}

fn units_of(session: &Session<'_>, product_id: &str) -> Result<Vec<ProductUnit>> {
    Ok(units_where(session, Some(product_id))?
        .into_iter()
        .map(|(_, unit)| unit)
        .collect())
}

/// The usable units of one product, or of all of them, with the product's id.
fn units_where(
    session: &Session<'_>,
    product_id: Option<&str>,
) -> Result<Vec<(String, ProductUnit)>> {
    let mut statement = session.connection().prepare(
        "SELECT x.id,x.unit_id,u.name,u.symbol,x.factor_num,x.factor_den,x.for_sale,x.for_purchase,x.is_base,x.barcode,x.product_id
         FROM product_unit x JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
         WHERE x.business_id=?1 AND (?2 IS NULL OR x.product_id=?2) AND x.is_active=1
         ORDER BY x.is_base DESC, x.factor_num/x.factor_den, lower(u.name)",
    )?;
    let rows = statement.query_map(params![session.business_id, product_id], |row| {
        Ok((
            row.get(10)?,
            ProductUnit {
                id: row.get(0)?,
                unit_id: row.get(1)?,
                unit_name: row.get(2)?,
                symbol: row.get(3)?,
                factor_num: row.get(4)?,
                factor_den: row.get(5)?,
                for_sale: row.get(6)?,
                for_purchase: row.get(7)?,
                is_base: row.get(8)?,
                barcode: row.get(9)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn detail(session: &Session<'_>, id: &str) -> Result<ProductDetail> {
    let product = product(session, id)?;
    Ok(ProductDetail {
        base_locked: base_is_locked(session, id)?,
        units: units_of(session, id)?,
        product,
    })
}

struct CleanProduct {
    sku: String,
    name: String,
    description: String,
    category_id: Option<String>,
    reorder_base: Option<i64>,
}

fn clean_product(input: &ProductInput) -> Result<CleanProduct> {
    let sku = text(&input.sku, "sku", "SKU", 40)?;
    if !sku
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " ._/-".contains(c))
    {
        return Err(OpsError::invalid(
            "sku",
            "SKU can use letters, digits, spaces and . _ / -",
        ));
    }
    let description = input.description.as_deref().unwrap_or_default().trim();
    if description.chars().count() > 1000
        || description
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(OpsError::invalid(
            "description",
            "Description is limited to 1000 plain characters.",
        ));
    }
    if input.qty_scale > MAX_SCALE {
        return Err(OpsError::invalid(
            "qtyScale",
            "Quantity precision is 0 to 6 decimal places.",
        ));
    }
    let reorder_base = input
        .reorder_level
        .as_deref()
        .map(str::trim)
        .filter(|level| !level.is_empty())
        .map(|level| amounts::to_base(level, 1, 1, input.qty_scale, "reorderLevel"))
        .transpose()?
        .filter(|level| *level > 0);
    Ok(CleanProduct {
        reorder_base,
        sku,
        name: text(&input.name, "name", "Product name", 160)?,
        description: description.to_owned(),
        category_id: input.category_id.clone().filter(|c| !c.is_empty()),
    })
}

fn check_sku(session: &Session<'_>, sku: &str, except: Option<&str>) -> Result<()> {
    let taken: bool = session.connection().query_row(
        "SELECT EXISTS(SELECT 1 FROM product WHERE business_id=?1 AND lower(sku)=lower(?2) AND id IS NOT ?3)",
        params![session.business_id, sku, except],
        |row| row.get(0),
    )?;
    if taken {
        return Err(OpsError::conflict("Another product already uses this SKU."));
    }
    Ok(())
}

fn check_category(session: &Session<'_>, category_id: &str) -> Result<()> {
    let active: Option<bool> = session
        .connection()
        .query_row(
            "SELECT is_active FROM category WHERE business_id=?1 AND id=?2",
            params![session.business_id, category_id],
            |row| row.get(0),
        )
        .optional()?;
    match active {
        None => Err(OpsError::NotFound("category")),
        Some(false) => Err(OpsError::invalid(
            "categoryId",
            "That category is inactive.",
        )),
        Some(true) => Ok(()),
    }
}

fn insert_base_unit(session: &Session<'_>, product_id: &str, unit_id: &str) -> Result<()> {
    session.connection().execute(
        "INSERT INTO product_unit(id,business_id,product_id,unit_id,factor_num,factor_den,
             for_sale,for_purchase,is_base,created_at)
         VALUES (?1,?2,?3,?4,1,1,1,1,1,?5)",
        params![
            new_id()?,
            session.business_id,
            product_id,
            unit_id,
            session.now
        ],
    )?;
    Ok(())
}

fn product_json(p: &Product) -> serde_json::Value {
    json!({
        "sku": p.sku, "name": p.name, "description": p.description, "category": p.category_name,
        "baseUnit": p.base_unit_name, "quantityDecimals": p.qty_scale, "reorderLevel": p.reorder_level, "active": p.is_active,
    })
}

pub fn list_products(db: &Database, actor: &Actor, filter: &ProductFilter) -> Result<ProductPage> {
    let limit = filter.limit.unwrap_or(200).clamp(1, MAX_PAGE);
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let status = filter.status.as_deref().and_then(|s| match s {
        "active" => Some(true),
        "inactive" => Some(false),
        _ => None,
    });
    let category = filter.category_id.as_deref().filter(|c| !c.is_empty());
    context::read(db, actor, |session| {
        session.require("product.view", Scope::Any)?;
        let sql = format!(
            "WITH RECURSIVE wanted(id) AS (
               SELECT ?4 UNION SELECT c.id FROM category c JOIN wanted w ON c.parent_id=w.id
               WHERE c.business_id=?1)
             SELECT {PRODUCT_COLUMNS}
             WHERE p.business_id=?1
               AND (?2 IS NULL OR instr(lower(p.sku),?2)>0 OR instr(lower(p.name),?2)>0
                    OR p.id IN (SELECT product_id FROM product_unit WHERE business_id=?1 AND is_active=1 AND lower(barcode)=?2))
               AND (?3 IS NULL OR p.is_active=?3)
               AND (?4 IS NULL OR p.category_id IN (SELECT id FROM wanted))
             ORDER BY lower(p.name), p.id LIMIT ?5"
        );
        let mut statement = session.connection().prepare(&sql)?;
        let mut items = statement
            .query_map(
                params![
                    session.business_id,
                    search,
                    status,
                    category,
                    i64::from(limit) + 1
                ],
                product_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(ProductPage { items, has_more })
    })
}

pub fn get_product(db: &Database, actor: &Actor, id: &str) -> Result<ProductDetail> {
    context::read(db, actor, |session| {
        session.require("product.view", Scope::Any)?;
        detail(session, id)
    })
}

pub fn create_product(
    db: &mut Database,
    actor: &Actor,
    input: &ProductInput,
) -> Result<ProductDetail> {
    context::write(db, actor, "Create product", |session| {
        insert_product(session, input)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn insert_product(session: &Session<'_>, input: &ProductInput) -> Result<ProductDetail> {
    session.require("product.create", Scope::Business)?;
    let clean = clean_product(input)?;
    unit(session, &input.base_unit_id)?;
    if let Some(category) = clean.category_id.as_deref() {
        check_category(session, category)?;
    }
    check_sku(session, &clean.sku, None)?;
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO product(id,business_id,sku,name,description,category_id,base_unit_id,qty_scale,created_at,updated_at,reorder_base)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9,?10)",
        params![id, session.business_id, clean.sku, clean.name, clean.description,
            clean.category_id, input.base_unit_id, input.qty_scale, session.now, clean.reorder_base],
    )?;
    insert_base_unit(session, &id, &input.base_unit_id)?;
    if let Some(code) = clean_barcode(input.barcode.as_deref())? {
        let base = units_of(session, &id)?
            .into_iter()
            .find(|u| u.is_base)
            .ok_or(OpsError::NotFound("product unit"))?;
        write_barcode(session, &base.id, Some(&code))?;
    }
    let created = detail(session, &id)?;
    session.audit(
        "product.created",
        "product",
        Some(&id),
        None,
        None,
        None,
        Some(product_json(&created.product)),
    )?;
    Ok(created)
}

pub fn update_product(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    input: &ProductInput,
) -> Result<ProductDetail> {
    context::write(db, actor, "Edit product", |session| {
        session.require("product.update", Scope::Business)?;
        let before = product(session, id)?;
        check_version(version, before.version)?;
        let clean = clean_product(input)?;
        unit(session, &input.base_unit_id)?;
        if clean.category_id != before.category_id
            && let Some(category) = clean.category_id.as_deref()
        {
            check_category(session, category)?;
        }
        check_sku(session, &clean.sku, Some(id))?;
        let base_changes =
            input.base_unit_id != before.base_unit_id || input.qty_scale != before.qty_scale;
        if base_changes && base_is_locked(session, id)? {
            return Err(OpsError::conflict(
                "Base unit and quantity precision cannot change once the product has stock records, prices or other units.",
            ));
        }
        session.connection().execute(
            "UPDATE product SET sku=?3,name=?4,description=?5,category_id=?6,base_unit_id=?7,qty_scale=?8,
                 version=version+1,updated_at=?9,reorder_base=?10 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, clean.sku, clean.name, clean.description,
                clean.category_id, input.base_unit_id, input.qty_scale, session.now, clean.reorder_base],
        )?;
        if input.base_unit_id != before.base_unit_id {
            session.connection().execute(
                "UPDATE product_unit SET is_active=0,retired_at=?3 WHERE business_id=?1 AND product_id=?2 AND is_base=1 AND is_active=1",
                params![session.business_id, id, session.now],
            )?;
            insert_base_unit(session, id, &input.base_unit_id)?;
        }
        let after = detail(session, id)?;
        session.audit(
            "product.updated",
            "product",
            Some(id),
            None,
            None,
            Some(product_json(&before)),
            Some(product_json(&after.product)),
        )?;
        Ok(after)
    })
}

pub fn set_product_active(
    db: &mut Database,
    actor: &Actor,
    id: &str,
    version: i64,
    active: bool,
) -> Result<ProductDetail> {
    let operation = if active {
        "Activate product"
    } else {
        "Deactivate product"
    };
    context::write(db, actor, operation, |session| {
        session.require("product.deactivate", Scope::Business)?;
        let before = product(session, id)?;
        check_version(version, before.version)?;
        if before.is_active != active {
            session.connection().execute(
                "UPDATE product SET is_active=?3,version=version+1,updated_at=?4 WHERE business_id=?1 AND id=?2",
                params![session.business_id, id, active, session.now],
            )?;
            let action = if active {
                "product.activated"
            } else {
                "product.deactivated"
            };
            session.audit(
                action,
                "product",
                Some(id),
                None,
                None,
                Some(json!({"active": before.is_active})),
                Some(json!({"active": active})),
            )?;
        }
        detail(session, id)
    })
}

fn unit_json(u: &ProductUnit) -> serde_json::Value {
    json!({
        "unit": u.unit_name, "factor": format!("{}/{}", u.factor_num, u.factor_den),
        "forSale": u.for_sale, "forPurchase": u.for_purchase, "barcode": u.barcode,
    })
}

pub fn add_product_unit(
    db: &mut Database,
    actor: &Actor,
    product_id: &str,
    input: &ProductUnitInput,
) -> Result<ProductDetail> {
    context::write(db, actor, "Add product unit", |session| {
        insert_product_unit(session, product_id, input)
    })
}

/// The same, inside the caller's transaction.
pub(crate) fn insert_product_unit(
    session: &Session<'_>,
    product_id: &str,
    input: &ProductUnitInput,
) -> Result<ProductDetail> {
    session.require("product.update", Scope::Business)?;
    let product = product(session, product_id)?;
    unit(session, &input.unit_id)?;
    let range = 1..=MAX_FACTOR;
    if !range.contains(&input.factor_num) || !range.contains(&input.factor_den) {
        return Err(OpsError::invalid(
            "factorNum",
            "Conversion numbers must be whole numbers from 1 to 1,000,000,000.",
        ));
    }
    let divisor = amounts::gcd(input.factor_num, input.factor_den);
    let (num, den) = (input.factor_num / divisor, input.factor_den / divisor);
    if !amounts::factor_is_representable(num, den, product.qty_scale) {
        return Err(OpsError::invalid(
            "factorDen",
            "One of this unit cannot be held exactly at the product's quantity precision.",
        ));
    }
    if units_of(session, product_id)?
        .iter()
        .any(|u| u.unit_id == input.unit_id)
    {
        return Err(OpsError::conflict(
            "This product already uses that unit. Retire it first to change the conversion.",
        ));
    }
    let id = new_id()?;
    session.connection().execute(
        "INSERT INTO product_unit(id,business_id,product_id,unit_id,factor_num,factor_den,for_sale,for_purchase,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![id, session.business_id, product_id, input.unit_id, num, den,
            input.for_sale, input.for_purchase, session.now],
    )?;
    if let Some(code) = clean_barcode(input.barcode.as_deref())? {
        write_barcode(session, &id, Some(&code))?;
    }
    let after = detail(session, product_id)?;
    let added = after.units.iter().find(|u| u.id == id).map(unit_json);
    session.audit(
        "product_unit.added",
        "product_unit",
        Some(&id),
        None,
        None,
        None,
        added,
    )?;
    Ok(after)
}

fn active_product_unit(session: &Session<'_>, id: &str) -> Result<(String, ProductUnit)> {
    let product_id: String = session
        .connection()
        .query_row(
            "SELECT product_id FROM product_unit WHERE business_id=?1 AND id=?2 AND is_active=1",
            params![session.business_id, id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(OpsError::NotFound("product unit"))?;
    let unit = units_of(session, &product_id)?
        .into_iter()
        .find(|u| u.id == id)
        .ok_or(OpsError::NotFound("product unit"))?;
    Ok((product_id, unit))
}

pub fn set_product_unit_use(
    db: &mut Database,
    actor: &Actor,
    product_unit_id: &str,
    for_sale: bool,
    for_purchase: bool,
) -> Result<ProductDetail> {
    context::write(db, actor, "Change unit use", |session| {
        session.require("product.update", Scope::Business)?;
        let (product_id, before) = active_product_unit(session, product_unit_id)?;
        session.connection().execute(
            "UPDATE product_unit SET for_sale=?3,for_purchase=?4 WHERE business_id=?1 AND id=?2",
            params![session.business_id, product_unit_id, for_sale, for_purchase],
        )?;
        let (_, after) = active_product_unit(session, product_unit_id)?;
        session.audit(
            "product_unit.updated",
            "product_unit",
            Some(product_unit_id),
            None,
            None,
            Some(unit_json(&before)),
            Some(unit_json(&after)),
        )?;
        detail(session, &product_id)
    })
}

/// What a scanner sends: printable, without spaces at the ends.
fn clean_barcode(code: Option<&str>) -> Result<Option<String>> {
    let code = code.unwrap_or_default().trim();
    if code.is_empty() {
        return Ok(None);
    }
    if !(3..=64).contains(&code.len()) || !code.chars().all(|c| c.is_ascii_graphic()) {
        return Err(OpsError::invalid(
            "barcode",
            "A barcode has 3 to 64 letters, digits or signs, without spaces.",
        ));
    }
    Ok(Some(code.to_owned()))
}

/// One code names one pack, so a scan can never pick the wrong product.
fn write_barcode(session: &Session<'_>, product_unit_id: &str, code: Option<&str>) -> Result<()> {
    if let Some(code) = code {
        let holder: Option<String> = session
            .connection()
            .query_row(
                "SELECT p.name||' ('||u.name||')' FROM product_unit x
                 JOIN product p ON p.business_id=x.business_id AND p.id=x.product_id
                 JOIN unit u ON u.business_id=x.business_id AND u.id=x.unit_id
                 WHERE x.business_id=?1 AND x.barcode=?2 AND x.is_active=1 AND x.id<>?3",
                params![session.business_id, code, product_unit_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(holder) = holder {
            return Err(OpsError::invalid(
                "barcode",
                format!("This barcode already belongs to {holder}."),
            ));
        }
    }
    session.connection().execute(
        "UPDATE product_unit SET barcode=?3 WHERE business_id=?1 AND id=?2",
        params![session.business_id, product_unit_id, code],
    )?;
    Ok(())
}

/// Gives a pack its barcode, or takes it away with an empty one.
pub fn set_barcode(
    db: &mut Database,
    actor: &Actor,
    product_unit_id: &str,
    code: Option<&str>,
) -> Result<ProductDetail> {
    context::write(db, actor, "Change barcode", |session| {
        session.require("product.update", Scope::Business)?;
        let (product_id, before) = active_product_unit(session, product_unit_id)?;
        write_barcode(session, product_unit_id, clean_barcode(code)?.as_deref())?;
        let (_, after) = active_product_unit(session, product_unit_id)?;
        if before.barcode != after.barcode {
            session.audit(
                "product_unit.updated",
                "product_unit",
                Some(product_unit_id),
                None,
                None,
                Some(unit_json(&before)),
                Some(unit_json(&after)),
            )?;
        }
        detail(session, &product_id)
    })
}

/// Stops a conversion being used. Records written with it keep their own copy.
pub fn retire_product_unit(
    db: &mut Database,
    actor: &Actor,
    product_unit_id: &str,
) -> Result<ProductDetail> {
    context::write(db, actor, "Retire product unit", |session| {
        session.require("product.update", Scope::Business)?;
        let (product_id, before) = active_product_unit(session, product_unit_id)?;
        if before.is_base {
            return Err(OpsError::conflict("The base unit cannot be retired."));
        }
        session.connection().execute(
            "UPDATE product_unit SET is_active=0,retired_at=?3 WHERE business_id=?1 AND id=?2",
            params![session.business_id, product_unit_id, session.now],
        )?;
        session.audit(
            "product_unit.retired",
            "product_unit",
            Some(product_unit_id),
            None,
            None,
            Some(unit_json(&before)),
            None,
        )?;
        detail(session, &product_id)
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductOption {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub is_active: bool,
    pub base_unit_symbol: String,
    pub qty_scale: u32,
    pub units: Vec<ProductUnit>,
}

/// Every product with its usable units, for the choosers on entry forms.
pub fn product_options(db: &Database, actor: &Actor) -> Result<Vec<ProductOption>> {
    context::read(db, actor, |session| {
        session.require("product.view", Scope::Any)?;
        let mut statement = session.connection().prepare(&format!(
            "SELECT {PRODUCT_COLUMNS} WHERE p.business_id=?1 ORDER BY lower(p.name), p.id"
        ))?;
        let products = statement
            .query_map([&session.business_id], product_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut units: HashMap<String, Vec<ProductUnit>> = HashMap::new();
        for (product_id, unit) in units_where(session, None)? {
            units.entry(product_id).or_default().push(unit);
        }
        products
            .into_iter()
            .map(|p| {
                Ok(ProductOption {
                    units: units.remove(&p.id).unwrap_or_default(),
                    id: p.id,
                    sku: p.sku,
                    name: p.name,
                    is_active: p.is_active,
                    base_unit_symbol: p.base_unit_symbol,
                    qty_scale: p.qty_scale,
                })
            })
            .collect()
    })
}
