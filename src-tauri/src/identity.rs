//! Tauri commands for business and owner identity. Rules live in the
//! `business-manager-identity` crate; these only move work off the UI thread.

use std::sync::Arc;

use business_manager_identity::{
    BusinessProfile, Identity, IdentityError, ProfileUpdate, Registration, Secret, SessionInfo,
};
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
    login: String,
    password: Secret,
) -> Result<SessionInfo, IdentityError> {
    run(state, move |s| s.login(&login, password)).await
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
pub async fn update_business_profile(
    state: State<'_, IdentityState>,
    update: ProfileUpdate,
) -> Result<BusinessProfile, IdentityError> {
    run(state, move |s| s.update_profile(update)).await
}
