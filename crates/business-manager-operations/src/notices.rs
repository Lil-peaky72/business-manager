//! The notice board on the dashboard.
//!
//! The owner writes to the whole business, one branch or one employee. Anyone
//! else with `notice.post`, such as the manager of a branch, writes only where
//! they hold it. Everybody reads what is meant for them and nothing else.

use bm_core::actor::Actor;
use business_manager_db::Database;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::context::{self, Scope, Session, new_id};
use crate::{OpsError, Result};

const POST: &str = "notice.post";
const MAX_LENGTH: usize = 600;
/// More than anyone reads; a board that is never cleared stays quick to open.
const MAX_SHOWN: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Audience {
    Business,
    Branch,
    Employee,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: String,
    pub text: String,
    pub audience: Audience,
    /// The branch or the employee.
    pub audience_name: Option<String>,
    /// Written to this person alone.
    pub for_me: bool,
    pub posted_by: String,
    pub posted_at: String,
    pub shown_until: Option<String>,
    pub may_remove: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoticeInput {
    pub text: String,
    /// At most one of these. Without either it is for the whole business.
    pub branch_id: Option<String>,
    pub employee_id: Option<String>,
    pub shown_until: Option<String>,
}

/// Whom this person may write to.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audiences {
    pub whole_business: bool,
    pub branches: Vec<Named>,
    /// Only those who sign in, as nobody else sees the board.
    pub employees: Vec<Named>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// Where someone works: their own branch, else the branches of their roles, else
/// the main shop.
const WORKS_AT: &str = "SELECT COALESCE(e.home_branch_id,
       CASE WHEN EXISTS(SELECT 1 FROM user_role r WHERE r.business_id=u.business_id AND r.user_id=u.id AND r.scope_branch_id IS NOT NULL)
            THEN NULL ELSE (SELECT id FROM branch b WHERE b.business_id=u.business_id AND b.code='MAIN') END)
     FROM app_user u LEFT JOIN employee e ON e.business_id=u.business_id AND e.linked_user_id=u.id
     WHERE u.business_id=?1 AND u.id=?2
     UNION SELECT r.scope_branch_id FROM user_role r WHERE r.business_id=?1 AND r.user_id=?2";

/// The branch of an employee. Without one they belong to the main shop.
const BRANCH_OF_EMPLOYEE: &str = "COALESCE(e.home_branch_id,(SELECT m.id FROM branch m WHERE m.business_id=e.business_id AND m.code='MAIN'))";

fn board(session: &Session<'_>) -> Result<Vec<Notice>> {
    let connection = session.connection();
    let works_at: Vec<String> = connection
        .prepare(WORKS_AT)?
        .query_map(params![session.business_id, session.user_id], |row| {
            row.get::<_, Option<String>>(0)
        })?
        .filter_map(rusqlite::Result::transpose)
        .collect::<rusqlite::Result<_>>()?;
    let mut statement = connection.prepare(&format!(
        "SELECT n.id,n.body,n.branch_id,b.name,n.employee_id,e.full_name,e.linked_user_id,{BRANCH_OF_EMPLOYEE},
                n.posted_by,p.display_name,n.created_at,n.shown_until
         FROM notice n
         LEFT JOIN branch b ON b.business_id=n.business_id AND b.id=n.branch_id
         LEFT JOIN employee e ON e.business_id=n.business_id AND e.id=n.employee_id
         LEFT JOIN app_user p ON p.business_id=n.business_id AND p.id=n.posted_by
         WHERE n.business_id=?1 AND n.removed_at IS NULL AND (n.shown_until IS NULL OR n.shown_until>=?2)
         ORDER BY n.created_at DESC,n.id"
    ))?;
    let mut rows = statement.query(params![session.business_id, session.today])?;
    let mut board = Vec::new();
    while let Some(row) = rows.next()? {
        let branch: Option<String> = row.get(2)?;
        let employee: Option<String> = row.get(4)?;
        let for_me = row.get::<_, Option<String>>(6)?.as_ref() == Some(&session.user_id);
        let mine = row.get::<_, String>(8)? == session.user_id;
        // Whoever may write there also sees what others wrote there.
        let (audience, audience_name, meant_for_me) = match (&branch, &employee) {
            (Some(branch), _) => (
                Audience::Branch,
                row.get(3)?,
                works_at.contains(branch) || session.allows(POST, Scope::Branch(branch)),
            ),
            (None, Some(_)) => {
                let works: Option<String> = row.get(7)?;
                (
                    Audience::Employee,
                    row.get(5)?,
                    for_me || works.is_some_and(|b| session.allows(POST, Scope::Branch(&b))),
                )
            }
            (None, None) => (Audience::Business, None, true),
        };
        if !meant_for_me && !mine && !session.is_owner {
            continue;
        }
        board.push(Notice {
            id: row.get(0)?,
            text: row.get(1)?,
            audience,
            audience_name,
            for_me,
            posted_by: row.get::<_, Option<String>>(9)?.unwrap_or_default(),
            posted_at: row.get(10)?,
            shown_until: row.get(11)?,
            may_remove: mine || session.is_owner,
        });
        if board.len() == MAX_SHOWN {
            break;
        }
    }
    Ok(board)
}

/// What is on the board for the person who asks.
pub fn list(db: &Database, actor: &Actor) -> Result<Vec<Notice>> {
    context::read(db, actor, board)
}

pub fn audiences(db: &Database, actor: &Actor) -> Result<Audiences> {
    context::read(db, actor, |session| {
        session.require(POST, Scope::Any)?;
        let named = |sql: &str| -> Result<Vec<(Named, Option<String>)>> {
            let mut statement = session.connection().prepare(sql)?;
            let rows = statement.query_map([&session.business_id], |row| {
                Ok((
                    Named {
                        id: row.get(0)?,
                        name: row.get(1)?,
                    },
                    row.get(2)?,
                ))
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let reachable = |rows: Vec<(Named, Option<String>)>| {
            rows.into_iter()
                .filter(|(_, branch)| {
                    branch
                        .as_deref()
                        .is_some_and(|b| session.allows(POST, Scope::Branch(b)))
                })
                .map(|(named, _)| named)
                .collect()
        };
        Ok(Audiences {
            whole_business: session.allows(POST, Scope::Business),
            branches: reachable(named(
                "SELECT id,name,id FROM branch WHERE business_id=?1 AND is_active=1 ORDER BY code<>'MAIN',lower(name)",
            )?),
            employees: reachable(named(&format!(
                "SELECT e.id,e.full_name,{BRANCH_OF_EMPLOYEE} FROM employee e
                 JOIN app_user u ON u.business_id=e.business_id AND u.id=e.linked_user_id AND u.status='active'
                 WHERE e.business_id=?1 AND e.status='active' ORDER BY lower(e.full_name)"
            ))?),
        })
    })
}

/// Lines stay lines; nothing else that cannot be seen is kept.
fn readable(text: &str) -> Result<String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err(OpsError::invalid("text", "Write the notice first."));
    }
    if text.chars().count() > MAX_LENGTH {
        return Err(OpsError::invalid(
            "text",
            "A notice has at most 600 characters.",
        ));
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(OpsError::invalid(
            "text",
            "Notice contains characters that cannot be used.",
        ));
    }
    Ok(text.to_owned())
}

/// Puts a notice on the board of everyone it is for.
pub fn post(
    db: &mut Database,
    actor: &Actor,
    request_id: &str,
    input: &NoticeInput,
) -> Result<Vec<Notice>> {
    context::write(db, actor, "Post a notice", |session| {
        if session.replay(request_id, input)?.is_some() {
            return board(session);
        }
        let connection = session.connection();
        let text = readable(&input.text)?;
        let given = |id: &Option<String>| id.clone().filter(|id| !id.is_empty());
        let (branch, employee) = (given(&input.branch_id), given(&input.employee_id));
        // This is not a record of a branch's stock or cash, so the owner may write
        // to every branch from any computer.
        let allowed = match (&branch, &employee) {
            (Some(_), Some(_)) => {
                return Err(OpsError::invalid(
                    "branchId",
                    "Choose a branch or an employee, not both.",
                ));
            }
            (None, None) => session.allows(POST, Scope::Business),
            (Some(branch), None) => {
                let open: Option<bool> = connection
                    .query_row(
                        "SELECT is_active FROM branch WHERE business_id=?1 AND id=?2",
                        params![session.business_id, branch],
                        |row| row.get(0),
                    )
                    .optional()?;
                if open != Some(true) {
                    return Err(OpsError::NotFound("branch"));
                }
                session.allows(POST, Scope::Branch(branch))
            }
            (None, Some(employee)) => {
                let found: Option<(Option<String>, bool)> = connection
                    .query_row(
                        &format!(
                            "SELECT {BRANCH_OF_EMPLOYEE},EXISTS(SELECT 1 FROM app_user u
                               WHERE u.business_id=e.business_id AND u.id=e.linked_user_id AND u.status='active')
                             FROM employee e WHERE e.business_id=?1 AND e.id=?2 AND e.status='active'"
                        ),
                        params![session.business_id, employee],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let (works, signs_in) = found.ok_or(OpsError::NotFound("employee"))?;
                let allowed = works.is_some_and(|b| session.allows(POST, Scope::Branch(&b)));
                if allowed && !signs_in {
                    return Err(OpsError::invalid(
                        "employeeId",
                        "This employee does not sign in, so they would not see it.",
                    ));
                }
                allowed
            }
        };
        if !allowed {
            return Err(OpsError::denied(POST));
        }
        let until = given(&input.shown_until);
        if let Some(until) = &until {
            session.check_date("shownUntil", until)?;
            if *until < session.today {
                return Err(OpsError::invalid(
                    "shownUntil",
                    "Choose today or a later date.",
                ));
            }
        }
        let id = new_id()?;
        connection.execute(
            "INSERT INTO notice(id,business_id,branch_id,employee_id,body,shown_until,posted_by,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, session.business_id, branch, employee, text, until, session.user_id, session.now],
        )?;
        session.remember(request_id, input, &id)?;
        // Whoever reads the history sees to whom, and not what someone was told.
        session.audit_event(
            "notice.posted",
            "notice",
            Some(&id),
            Some(json!({"branchId": branch, "employeeId": employee, "shownUntil": until})),
        )?;
        board(session)
    })
}

/// Takes a notice down everywhere. Its writer may, and the owner.
pub fn remove(db: &mut Database, actor: &Actor, id: &str) -> Result<Vec<Notice>> {
    context::write(db, actor, "Take down a notice", |session| {
        let found = board(session)?
            .into_iter()
            .find(|notice| notice.id == id)
            .ok_or(OpsError::NotFound("notice"))?;
        if !found.may_remove {
            return Err(OpsError::denied(POST));
        }
        session.connection().execute(
            "UPDATE notice SET removed_at=?3,removed_by=?4,version=version+1 WHERE business_id=?1 AND id=?2",
            params![session.business_id, id, session.now, session.user_id],
        )?;
        session.audit_event("notice.removed", "notice", Some(id), None)?;
        board(session)
    })
}
