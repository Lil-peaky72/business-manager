//! Tauri commands for business and owner identity. Rules live in the
//! `business-manager-identity` crate; these only move work off the UI thread.

use std::sync::Arc;

use bm_core::actor::{Actor, ActorProvider};
use business_manager_db::Database;
use business_manager_identity::{
    staff::{self, Account, AccountInput},
    BusinessProfile, Identity, IdentityError, Registration, Secret, SessionInfo,
};
use business_manager_operations::{money, OpsError};
use tauri::State;

use crate::database::EncryptedDatabase;

pub type Service = Identity<Arc<EncryptedDatabase>>;
pub type IdentityState = Arc<Service>;

async fn run<T: Send + 'static>(
    state: State<'_, IdentityState>,
    operation: impl FnOnce(&Service) -> Result<T, IdentityError> + Send + 'static,
) -> Result<T, IdentityError> {
    let service = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || operation(&service))
        .await
        .map_err(|_| IdentityError::Internal)?
}

#[tauri::command]
pub async fn business_registered(state: State<'_, IdentityState>) -> Result<bool, IdentityError> {
    run(state, |s| s.is_registered()).await
}

#[tauri::command]
pub async fn register_business(
    state: State<'_, IdentityState>,
    registration: Registration,
) -> Result<(), IdentityError> {
    run(state, move |s| s.register(registration)).await
}

#[tauri::command]
pub async fn login(
    state: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    login: String,
    password: Secret,
) -> Result<SessionInfo, IdentityError> {
    let session = run(state.clone(), move |s| s.login(&login, password)).await?;
    if session.is_owner {
        // Signing in does not depend on this. It is tried again the next time.
        let _ = manage(state, database, money::start_expense_categories).await;
    }
    Ok(session)
}

#[tauri::command]
pub async fn logout(state: State<'_, IdentityState>) -> Result<(), IdentityError> {
    run(state, |s| {
        s.logout();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn current_session(
    state: State<'_, IdentityState>,
) -> Result<SessionInfo, IdentityError> {
    run(state, |s| s.current_session()).await
}

#[tauri::command]
pub async fn business_profile(
    state: State<'_, IdentityState>,
) -> Result<BusinessProfile, IdentityError> {
    run(state, |s| s.profile()).await
}

#[tauri::command]
pub async fn change_password(
    state: State<'_, IdentityState>,
    current: Secret,
    new_password: Secret,
) -> Result<SessionInfo, IdentityError> {
    run(state, move |s| s.change_password(current, new_password)).await
}

async fn manage<T: Send + 'static>(
    state: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    operation: impl FnOnce(&mut Database, &Actor) -> Result<T, OpsError> + Send + 'static,
) -> Result<T, OpsError> {
    let (identity, database) = (state.inner().clone(), database.inner().clone());
    tauri::async_runtime::spawn_blocking(move || {
        let actor = identity
            .require_actor()
            .map_err(|_| OpsError::NotAuthenticated)?;
        database.with_business(|db| operation(db, &actor))
    })
    .await
    .map_err(|e| OpsError::Storage(e.to_string()))?
}

#[tauri::command]
pub async fn list_staff_accounts(
    state: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
) -> Result<Vec<Account>, OpsError> {
    manage(state, database, |db, actor| staff::list_accounts(db, actor)).await
}

#[tauri::command]
pub async fn save_staff_account(
    state: State<'_, IdentityState>,
    database: State<'_, Arc<EncryptedDatabase>>,
    input: AccountInput,
) -> Result<Account, OpsError> {
    manage(state, database, move |db, actor| {
        staff::save_account(db, actor, &input)
    })
    .await
}
