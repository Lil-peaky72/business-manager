# Milestone 4 — Identity, Employees and Access Administration

**Status:** Implementation merged; milestone scope closed  
**Merged pull request:** [#7 — Milestone 4 Phase B desktop administration UI](https://github.com/Lil-peaky72/business-manager/pull/7)  
**Merge commit:** `7e1ae03eeac4b75550c24c531a897666dd95f343`  
**Date:** 2026-12-29

## Delivered

- First-run business registration and owner account creation.
- Owner sign-in, sign-out, in-process authenticated session, session expiry and account lockout protections.
- Business profile viewing and editing.
- Employee directory with create, edit, deactivate and reactivate operations.
- Seeded wholesale staff role profiles: Seller, Store Manager, Cashier and Inventory Clerk.
- Custom role creation and permission assignment against the backend's real permission catalogue.
- Read-only audit history for supported administration changes.
- Rust/Tauri command boundary derives the actor from the authenticated local session; the webview cannot choose the acting user, business, branch or device.
- Premium responsive dashboard backed by local employee, role and audit records. No sample sales, stock or financial totals are presented.
- Updated standalone HTML design prototype.

## Scope boundaries

- Employee sign-in and linking employee records to individual staff accounts are not delivered in this milestone.
- Seller and the other seeded profiles are available as employee position choices. They do not create staff login accounts.
- The permission catalogue currently covers employee, role and audit administration. Operational permissions will be added with the relevant operational modules.
- Inventory, sales, purchasing, cash and reporting remain future milestones.
- No cloud sync, licensing service, web dashboard, installer release or deployment is included.

## Validation and release notes

- The implementation is merged to `main`.
- The owner has previously smoke-tested the Milestone 3 desktop shell and local database. The newly merged Milestone 4 interface still requires a fresh desktop build and owner acceptance test.
- CI was intentionally not used as the completion gate for this milestone. No claim is made here that the latest commit has a fresh passing CI run.
- This sign-off closes the Milestone 4 implementation scope; it does not certify production readiness or replace the outstanding Milestone 3 recovery, backup/restore, installer and security-release work.

## Acceptance

Milestone 4 is closed for its approved scope: local business identity, owner authentication, employee administration, role/permission administration, audit visibility and the associated dashboard experience are implemented and merged. The scope boundaries above remain explicit and carry forward to the relevant later milestones.
