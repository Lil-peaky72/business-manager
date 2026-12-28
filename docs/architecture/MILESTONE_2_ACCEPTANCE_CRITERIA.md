# Business Manager — Milestone 2 Acceptance Criteria

**Status:** CLOSED — owner-accepted architecture documentation milestone, 2026-12-28. This closes design documentation only; it does not approve every proposed ADR, resolve the open-decision register, authorize implementation, or claim that security controls have been built or tested.

## 1. Document criteria

The author's self-check is not owner acceptance.

| ID | Criterion | Evidence |
|---|---|---|
| M2-01 | Seven architecture documents exist | `docs/architecture/` |
| M2-02 | Every FR maps to a design section | §3 |
| M2-03 | Every entity in the brief is modelled with keys and constraints | [Database](DATABASE_DESIGN.md) |
| M2-04 | Single PC, LAN, multi-branch and internet sync are distinguished | [Sync §1](SYNC_ARCHITECTURE.md#1-four-situations-kept-distinct) |
| M2-05 | No floating point or last-write-wins for posted records | Database §1, Sync §8 |
| M2-06 | Tenant, branch and support boundaries are explicit | [Security](SECURITY_ARCHITECTURE.md) |
| M2-07 | Licensing keeps manual vendor control and data export | [Licensing](LICENSING_ARCHITECTURE.md) |
| M2-08 | Unresolved decisions are marked with safe interim behaviour | [Decisions §2](ARCHITECTURE_DECISIONS.md#2-owner-decisions-needed) |
| M2-09 | Contradictions with Milestone 1 are reported, not silently fixed | [Decisions §3](ARCHITECTURE_DECISIONS.md#3-findings-against-the-approved-baseline) |
| M2-10 | Diagram source blocks and local document links are present and cross-referenced; rendered diagram/browser validation is explicitly deferred to implementation quality checks | Source review; no rendered Mermaid or browser QA is claimed |

## 2. Gate for starting implementation

Milestone 2 closure is not authorization to start implementation. The product owner must separately authorize Milestone 3 after reviewing the open decisions that affect its scope. Proposed architecture choices remain proposals unless explicitly marked owner-decided in the decision register.

| ID | Owner must |
|---|---|
| G-01 | Accept or change ADR-01 to ADR-08, ADR-11 and ADR-12 |
| G-02 | Decide D-25, or explicitly limit the first build to one PC |
| G-03 | Decide D-04, D-05, D-10 and D-03 before sales posting |
| G-04 | Disposition findings F-1 to F-8 |
| G-05 | Approve hosting and budget before any server work |

## 3. Traceability

| Requirement | Design | Later verification |
|---|---|---|
| FR-01 identity | Database §2 | AC-01, AC-05 |
| FR-02 organization | Database §2, §10 | AC-03, AC-04 |
| FR-03 access | Security §2, §3 | AC-02, AC-06 to AC-11 |
| FR-04, FR-05 products, units | Database §3 | AC-12 to AC-15, AC-17 |
| FR-06 pricing | Database §3, §5 | AC-16, AC-17 |
| FR-07 inventory | Database §4 | AC-18 to AC-25 |
| FR-08, FR-09 sales, documents | Database §5; Sync §2 | AC-26 to AC-33 |
| FR-10 credit | Database §5 | AC-34 to AC-36 |
| FR-11 returns | Database §5 | AC-37 to AC-40 |
| FR-12 purchasing | Database §6 | AC-41 to AC-45 |
| FR-13 cash | Database §7 | AC-46 to AC-50 |
| FR-14 reports | Database §11; System §5 | AC-51 to AC-53 |
| FR-15 audit | Database §8; Security §8 | AC-54, AC-55 |
| FR-16, FR-17 offline, sync | Sync | AC-56 to AC-61 |
| FR-18 recovery | System §7; Security §10 | AC-62, AC-63 |
| FR-19 licensing | Licensing | AC-64, AC-65, AC-68 |
| FR-20 support boundary | Security §9 | AC-66, AC-67 |

AC-69 to AC-75 concern Milestone 1 documentation and are not re-tested here.

## 4. Architecture proofs for early implementation

These are future tests. None has been run. No application code, database migration, security test, synchronization test, recovery drill, load test or rendered UI verification was part of Milestone 2.

| ID | Proof |
|---|---|
| P-01 | Forced power-off during 1,000 postings leaves no partial transaction |
| P-02 | A repeated command or event creates one record |
| P-03 | `stock_balance` equals the ledger after random operations and delivery orders |
| P-04 | Cross-tenant and cross-branch attempts fail through every entry point |
| P-05 | An unpaired device cannot use the hub |
| P-06 | Restore on a second PC yields identical reconciled balances and unused document numbers |
| P-07 | Expired and revoked licences still allow export and restore |
| P-08 | SQLite or SQLCipher version in the build includes the WAL-reset fix |
| P-09 | Posting speed and backup time are acceptable on the lowest pilot PC (targets OPEN) |
