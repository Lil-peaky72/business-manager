//! The authenticated-actor contract (docs/architecture/AUTHENTICATED_ACTOR.md).
//! Feature services depend on this module, never on the identity implementation.

/// Who is performing a command. Obtain it fresh for every command; do not store it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub business_id: String,
    pub user_id: String,
    /// Correlates the commands of one sign-in. It is not a credential.
    pub session_id: String,
    /// True when this user is `business.owner_user_id`.
    pub is_owner: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorError {
    /// Nobody is signed in, or the session ended.
    NotAuthenticated,
    /// Authentication could not be checked. Deny the command.
    Unavailable,
}

pub trait ActorProvider: Send + Sync {
    /// Re-checks the session and account, and counts as user activity.
    fn require_actor(&self) -> Result<Actor, ActorError>;
}
