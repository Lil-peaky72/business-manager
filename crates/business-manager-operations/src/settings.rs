//! The business profile: what the owner tells the app about the business.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::context::{self, Session, optional_text, text};
use crate::costing::Method;
use crate::{OpsError, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessDetails {
    pub name: String,
    /// Fixed when the business was registered.
    pub currency: String,
    pub time_zone: String,
    pub locale: String,
    pub tax_number: String,
    pub address: String,
    pub phone: String,
    pub email: String,
    pub is_active: bool,
    pub costing_method: Method,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessDetailsInput {
    pub name: String,
    pub time_zone: String,
    pub locale: String,
    pub tax_number: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}

fn load(session: &Session<'_>) -> Result<BusinessDetails> {
    Ok(session.connection().query_row(
        "SELECT name,currency,time_zone,locale,tax_number,address,phone,email,status='active',costing_method
         FROM business WHERE id=?1",
        [&session.business_id],
        |row| {
            Ok(BusinessDetails {
                name: row.get(0)?,
                currency: row.get(1)?,
                time_zone: row.get(2)?,
                locale: row.get(3)?,
                tax_number: row.get(4)?,
                address: row.get(5)?,
                phone: row.get(6)?,
                email: row.get(7)?,
                is_active: row.get(8)?,
                costing_method: Method::from_code(&row.get::<_, String>(9)?),
            })
        },
    )?)
}

/// Every signed-in user sees which business they work in.
pub fn business_details(db: &Database, actor: &Actor) -> Result<BusinessDetails> {
    context::read(db, actor, load)
}

fn shaped(value: &str, field: &'static str, label: &str, extra: &str) -> Result<String> {
    let value = text(value, field, label, 64)?;
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    {
        Ok(value)
    } else {
        Err(OpsError::invalid(field, format!("{label} is not valid.")))
    }
}

/// Owner only.
pub fn update_business_details(
    db: &mut Database,
    actor: &Actor,
    input: &BusinessDetailsInput,
) -> Result<BusinessDetails> {
    context::write(db, actor, "Edit business profile", |session| {
        if !session.is_owner {
            return Err(OpsError::denied("business.update"));
        }
        let before = load(session)?;
        let name = text(&input.name, "name", "Business name", 160)?;
        let time_zone = shaped(&input.time_zone, "timeZone", "Time zone", "/_+-")?;
        let locale = shaped(&input.locale, "locale", "Language and region", "-")?;
        let optional = |value: &Option<String>, field, label, max| {
            optional_text(value.as_deref().unwrap_or_default(), field, label, max)
        };
        let tax_number = optional(&input.tax_number, "taxNumber", "TIN", 40)?;
        let address = optional(&input.address, "address", "Location", 240)?;
        let phone = optional(&input.phone, "phone", "Phone", 40)?;
        let email = optional(&input.email, "email", "Email", 254)?;
        let plausible = email.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty() && host.contains('.') && !email.contains(' ')
        });
        if !email.is_empty() && !plausible {
            return Err(OpsError::invalid(
                "email",
                "Enter an email such as name@example.com.",
            ));
        }
        session.connection().execute(
            "UPDATE business SET name=?2,time_zone=?3,locale=?4,tax_number=?5,address=?6,phone=?7,email=?8,updated_at=?9
             WHERE id=?1",
            params![session.business_id, name, time_zone, locale, tax_number, address, phone, email, session.now],
        )?;
        let after = load(session)?;
        let summary = |d: &BusinessDetails| {
            json!({
                "name": d.name, "timeZone": d.time_zone, "language": d.locale, "tin": d.tax_number,
                "location": d.address, "phone": d.phone, "email": d.email,
            })
        };
        session.audit(
            "business.updated",
            "business",
            Some(&session.business_id),
            None,
            None,
            Some(summary(&before)),
            Some(summary(&after)),
        )?;
        Ok(after)
    })
}

/// Owner only. Changes how cost is worked out from now on, for past periods too,
/// because cost is never stored. No record changes.
pub fn set_costing_method(
    db: &mut Database,
    actor: &Actor,
    method: Method,
) -> Result<BusinessDetails> {
    context::write(db, actor, "Change stock costing method", |session| {
        if !session.is_owner {
            return Err(OpsError::denied("business.update"));
        }
        let before = load(session)?;
        if before.costing_method != method {
            session.connection().execute(
                "UPDATE business SET costing_method=?2,updated_at=?3 WHERE id=?1",
                params![session.business_id, method.code(), session.now],
            )?;
            session.audit(
                "business.costing_changed",
                "business",
                Some(&session.business_id),
                None,
                None,
                Some(json!({"method": before.costing_method})),
                Some(json!({"method": method})),
            )?;
        }
        load(session)
    })
}
