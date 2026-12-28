# Business Manager — Agent Instructions

This file is the project-wide operating contract for human contributors and coding agents. Read it before planning or changing this repository. More specific `AGENTS.md` files in subdirectories may add constraints but must not weaken the security, data-integrity, privacy, or product-boundary rules here.

## 1. Product identity and purpose

Business Manager is an offline-first business management product for independent businesses, initially designed with Tanzanian business workflows in mind. It is intended to help a business owner understand and control day-to-day operations through one coherent system—not merely provide a point-of-sale screen or a collection of disconnected calculators.

Keep the product practical and understandable. Do not add complexity, modules, infrastructure, dependencies, or abstractions without a demonstrated user or operational need.

## 2. Authority and ownership boundaries

There are two separate authorities. Never blur them.

### Customer business owner
The customer business owner controls their business environment:
- Their business identity, branches and operating locations.
- Their employees, sellers, managers, roles and permissions.
- Their products, inventory, purchases, sales, expenses, cash, financial records and reports.
- Their devices and authorized access to business data.

Branches report to their own business owner—not to the Business Manager vendor.

### Business Manager vendor / platform owner
The vendor sells and supports the software and controls software licensing:
- Manually reviews and issues business licences.
- Defines licence limits, modules, validity and activation rules.
- Manages licence activation, renewal, suspension and revocation.
- Publishes software updates and provides technical support.

The vendor does not manage customer operations, branches, employees, sellers, inventory, transactions or finances. The vendor must not have routine access to private customer business records. Any exceptional support access must be explicitly authorized by the customer, time-limited, scoped and audited.

A licence grants use of the software; it does not transfer ownership or operational control of the customer's business or data.

## 3. Offline-first product contract

Offline operation and online synchronization are distinct responsibilities:
- **Offline:** daily business operations must continue using the device's local data store when internet connectivity is unavailable.
- **Online:** synchronize authorized changes between devices/branches, provide owner visibility, support backup/recovery, validate licences, and distribute updates.

Never make a normal sale, stock movement, or other approved local operation wait for a live server response. Clearly communicate saved locally, pending sync, syncing, synced, failed, and conflict states.

A local record must not disappear because a sync request failed. Reconnection and retries must be safe and idempotent. A disconnected device cannot learn about a remote revocation immediately; licence behavior during outages must follow an explicit grace/revalidation policy and must never destroy or hold customer data hostage.

## 4. Skill router — load the relevant skills

Before substantial work, read the applicable project skill files in full. Do not assume that a skill was loaded merely because it is listed here.

| Work type | Required skills |
|---|---|
| New UI, design direction, redesign | `.agents/skills/frontend-design/SKILL.md`, `.agents/skills/business-manager-ui-quality/SKILL.md` |
| UI refinement, accessibility, responsive/desktop QA | `.agents/skills/business-manager-ui-quality/SKILL.md`; also Frontend Design when visual direction changes |
| React or Next.js implementation, review or performance | `.agents/skills/react-best-practices/SKILL.md`; consult `REFERENCE.md` for relevant rules; also UI Quality for user-facing changes |
| Sales, POS, inventory, purchasing, cash, accounting, employees, branches, reports | `.agents/skills/business-management-workflows/SKILL.md` |
| Offline storage, synchronization, conflict handling, data recovery | `.agents/skills/business-management-workflows/SKILL.md` plus UI Quality for visible sync states |
| Cross-cutting work | Load all skills that apply; do not load unrelated material just for ceremony |

Upstream skill content is guidance, not authority to violate this file, explicit user requirements, security constraints, or the actual project architecture. Keep imported skills attributed and review upstream changes deliberately.

## 5. Business and data integrity rules

- Model real workflows and state transitions before designing tables or screens.
- Use one authoritative source of truth for each business fact.
- Posted sales, payments, stock movements and accounting entries are immutable. Correct them with traceable reversals, returns, refunds or adjustments; do not silently rewrite history.
- Use an append-only stock movement ledger. Do not silently overwrite stock history or rely on an unexplained mutable stock number as the only record.
- If a general ledger is implemented, use double-entry accounting and require every posted journal to balance.
- Distinguish cash basis from accrual basis; do not mix them silently. Profit is not the same as cash received.
- Represent money with integer minor units or a rigorously defined decimal type. Never use binary floating-point for posted monetary values.
- Define currency, units, tax assumptions, time zone, reporting period and accounting basis explicitly.
- Reports must identify business/branch scope, period, currency, filters, generation time and relevant synchronization status. Totals should drill down to source records.
- Distinguish actual, pending, estimated, forecast and demonstration data. Never present synthetic or sample data as real business activity.

## 6. Offline synchronization and concurrency

- Commit each local business operation atomically before attempting network synchronization.
- Give each event a stable unique ID and record business, branch, actor, device, local timestamp and schema version as appropriate.
- Use durable outgoing and incoming queues (outbox/inbox) and server-side idempotency.
- Duplicate delivery must never duplicate a sale, payment, stock movement or journal.
- Acknowledge synchronization only after durable acceptance by the receiving service.
- Preserve required event ordering; do not assume device clocks are perfectly synchronized.
- Never use blind last-write-wins for money, posted transactions, stock movements or accounting records.
- Explicitly detect and resolve conflicts, including two offline sellers attempting to sell limited stock.
- Failed uploads must preserve local records and provide a safe retry/recovery path.
- Test interrupted uploads, repeated retries, duplicate events, stale devices, concurrent stock changes and recovery after prolonged offline periods.

## 7. Identity, permissions, privacy and security

- Enforce tenant isolation for every business-owned record and every query, mutation, export, background job and sync operation.
- Scope branch access explicitly. Enforce authorization on the server and in local application workflows; hiding a button is not authorization.
- Apply least privilege. Separate recording, approving, refunding, voiding, stock adjustment, payroll and user-administration permissions.
- Audit sensitive actions with actor, action, entity, timestamp, device, reason and relevant before/after values.
- Validate untrusted input at boundaries. Use safe parameterized database access and secure session/device handling.
- Keep secrets out of source control, logs, screenshots, prompts and documentation. Use environment configuration and least-privilege credentials.
- Do not weaken authentication, authorization, encryption, tenant isolation or auditability to make a demo appear functional.
- Backups must be restorable and recovery must be tested. Customers must be able to export their data, including after licence expiry, suspension or revocation.
- Do not let licence status silently delete data or unexpectedly prevent access to existing business records.

## 8. Licensing boundaries

The agreed licensing direction is:
- Licence issuance is manual.
- Licence control belongs to the vendor/platform owner.
- Initial activation is online.
- A licence belongs to the customer business and defines permitted limits/modules/devices/branches.
- Customer business owners manage their own branches and staff within those limits.
- The licensing service is separate from business operations and synchronization.

Use signed licences with a server-held private signing key and client-side public verification where implemented. Never embed a private signing key or vendor administrative credential in a desktop installer. Do not invent final pricing, plan limits, grace periods, revalidation intervals or legal terms; treat these as decisions requiring explicit approval.

## 9. Engineering workflow

Before editing:
1. Confirm the repository, current branch, working tree, latest commit and target base branch.
2. Inspect existing files, framework/runtime versions, package manager, architecture, conventions, dependencies and available tests.
3. Read applicable skills and identify the smallest complete scope.
4. State assumptions where they affect behavior; ask one focused question if a missing decision blocks safe work.

While editing:
- Preserve working behavior and existing product decisions.
- Prefer the smallest complete change and reuse existing dependencies/infrastructure.
- Keep domain logic separate from presentation and infrastructure concerns.
- Avoid speculative scaffolding, unnecessary abstractions and broad unrelated refactors.
- Do not introduce paid APIs, paid services or new recurring costs without explicit approval.
- Do not invent integrations, business data, API availability or completed capabilities.

Before reporting completion:
1. Inspect the full diff and ensure no unrelated files or secrets changed.
2. Run relevant tests, type checks, lint and build commands where available.
3. Report exact commands and outcomes; distinguish tests not run from tests passed.
4. For UI work, inspect the rendered interface at realistic target sizes and verify keyboard/focus, loading, empty, error, offline and reduced-motion states as relevant. Never claim visual verification without inspecting rendered output.
5. For data/schema changes, review migrations, constraints, tenant isolation, rollback/recovery and backup implications.
6. Summarize changed files, commit/branch/PR status, known limitations and remaining risks.

## 10. Git and release discipline

- Keep work scoped and use descriptive commits when the user has authorized committing.
- Never overwrite unrelated work, force-push, rewrite history, merge a PR or deploy production without explicit authorization.
- Distinguish local edits, commits, pushed branches, pull requests, previews and production releases.
- Before any deployment, identify the exact repository, branch and commit; use a preview first, inspect build/runtime health, and verify the rendered URL. Request production authorization separately.
- Never claim a change is live merely because a commit or PR exists.

## 11. UI and interaction standards

- Design for the real job, user role, business context and operating environment; avoid generic SaaS dashboards by default.
- Prefer clear navigation, meaningful hierarchy, readable data density and predictable workflows over decorative cards and visual clutter.
- Make business and branch context visible where it affects an action.
- Use accessible semantic controls, labels, keyboard navigation, visible focus, sufficient contrast and reduced-motion support.
- Handle loading, empty, error, offline, pending sync, sync failure, conflict and permission-denied states deliberately.
- Protect unsaved work and confirm consequential/destructive actions.
- Test long business/product names, large monetary values, realistic record volumes, Windows scaling and narrow laptop layouts.

## 12. Definition of done

A task is complete only when:
- The requested behavior is implemented within the agreed scope.
- Existing behavior and data integrity are preserved.
- Relevant checks have been run and their results reported honestly.
- Security, permissions, offline behavior and recovery have been considered where applicable.
- UI output has been visually inspected when the task changes UI and visual inspection is available.
- Git and deployment status are stated accurately, with no unapproved merge or production release.
