# Authenticated actor contract

For any feature that needs to know who is acting, including Milestone 4 A2. Depend on `bm_core::actor` only; do not import `business-manager-identity`.

## Definition

`src-tauri/crates/bm-core/src/actor.rs`:

```rust
pub struct Actor {
    pub business_id: String,
    pub user_id: String,
    pub session_id: String,
    pub is_owner: bool,
}

pub enum ActorError {
    NotAuthenticated,
    Unavailable,
}

pub trait ActorProvider: Send + Sync {
    fn require_actor(&self) -> Result<Actor, ActorError>;
}
```

## Rules for consumers

1. Call `require_actor` at the start of every command. Never cache an `Actor`.
2. Take `business_id` and `user_id` from the actor, never from the webview.
3. Deny on any error.
4. `is_owner` is the only authority this contract grants. Permissions for anyone else are the consumer's to define.
5. `session_id` is for correlation. It is not a credential.
6. Do not call `require_actor` while holding the database lock: it takes that lock itself.
7. Tests implement `ActorProvider` themselves.

## What the identity implementation guarantees

- The session, its account (`active`) and the business (`active`) are re-checked on every call.
- Any change to `app_user.status` or `app_user.password_hash` ends that user's sessions through database triggers, whichever code makes it. Re-enabling an account does not revive a session.
- Sessions live in memory: none survives logout or an application restart.

## Current limits

Only the business owner can sign in, so `is_owner` is always true today. Employee sign-in needs a later change to the identity crate; the contract does not change.
