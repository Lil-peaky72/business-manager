# Business Manager — Acceptance Criteria

**Status:** Owner-approved acceptance baseline; Milestone 1 closed 2026-12-28. Criteria define future verification outcomes and do not claim that implementation or testing has occurred.

## Business and organization
- **AC-01** Owner creates business profile with required identity and base currency.
- **AC-02** Staff cannot replace or elevate themselves to owner.
- **AC-03** Owner creates branch/warehouse in correct business hierarchy.
- **AC-04** Branch-A user cannot read Branch-B data through UI, direct access, search, export or sync.
- **AC-05** Critical settings changes retain actor and timestamp.

## Users and permissions
- **AC-06** Owner creates/disables named users and assigns roles/branch scope.
- **AC-07** Seller without override permission cannot apply restricted discount.
- **AC-08** Cashier without refund permission cannot issue refund.
- **AC-09** Stock controller cannot approve restricted adjustment without permission.
- **AC-10** Denied operation makes no partial data change.
- **AC-11** Disabling user preserves historical transaction attribution.

## Products, units and prices
- **AC-12** Authorized user creates product with unique SKU/name/category/base unit.
- **AC-13** Duplicate SKU handling prevents accidental duplicate identity.
- **AC-14** Configured carton-to-piece conversion produces consistent quantity within defined precision.
- **AC-15** Zero/negative conversion factor is rejected.
- **AC-16** Quantity price break applies only when documented threshold/rule is met.
- **AC-17** Posted line retains applied price, discount, unit and conversion context after master-data change.

## Inventory
- **AC-18** Opening stock creates traceable movement with product/location/quantity/unit/actor/source.
- **AC-19** Goods receipt adds only actually received and posted quantity.
- **AC-20** Partial receipt leaves remaining quantity distinguishable.
- **AC-21** Transfer has linked dispatch/receipt; discrepancy remains visible.
- **AC-22** Count preserves expected/count/variance/reason/approval.
- **AC-23** Posted movement cannot be silently edited/deleted by ordinary user.
- **AC-24** Stock view reconciles to applicable posted movements.
- **AC-25** Negative stock/concurrent offline events follow approved policy, never blind last-write-wins.

## Sales and documents
- **AC-26** Seller creates draft with customer/items/quantities/units/prices.
- **AC-27** Posting validates required fields and permission.
- **AC-28** Posting creates exactly one sale and corresponding stock/payment events as applicable.
- **AC-29** Retrying after timeout does not create duplicate sale.
- **AC-30** Posted sale cannot be edited in place; correction is linked event.
- **AC-31** Invoice/receipt contains business identity, unique reference, lines, quantities, unit prices, discounts, tax treatment, totals, payment state and date/time.
- **AC-32** Cash/part-paid/credit statuses follow approved customer and permission rules.
- **AC-33** Sale completes offline and remains retrievable after restart.

## Customer payments and returns
- **AC-34** Payment records amount, method, reference, actor and time.
- **AC-35** Allocation cannot exceed available payment/eligible receivable without explicit approved treatment.
- **AC-36** Statement reconciles invoices, credit notes and allocated/unallocated payments.
- **AC-37** Return cannot exceed eligible unreturned quantity without privileged exception.
- **AC-38** Return links original sale and creates appropriate stock disposition.
- **AC-39** Refund and customer-credit outcomes are separately identifiable/auditable.
- **AC-40** Original sale remains unchanged after return/refund.

## Purchasing and suppliers
- **AC-41** Purchase order records supplier/items/ordered quantities/cost/destination.
- **AC-42** Partial receipt does not mark full order received.
- **AC-43** Supplier invoice remains distinct from ordered and received values.
- **AC-44** Supplier payments support partial allocation and preserve history.
- **AC-45** Supplier balance reconciles to invoices, credits and payments under chosen accounting basis.

## Cash and expenses
- **AC-46** Register opening records amount and actor.
- **AC-47** Receipts, expenses, supplier payments, refunds, transfers and drops remain separately classified.
- **AC-48** Close compares expected and counted amount by configured method/register.
- **AC-49** Variance reason/approval is captured when required; original count remains.
- **AC-50** Expense is not automatically treated as supplier payment, owner drawing or asset purchase.

## Reports and audit
- **AC-51** Report displays business/branch, period, currency, filters, generation time and sync status.
- **AC-52** Totals drill down to source records.
- **AC-53** Demo/estimated/forecast data is visibly distinct from actual.
- **AC-54** Sensitive action records actor/action/entity/time/device/reason as required.
- **AC-55** Ordinary users cannot silently edit/delete audit history.

## Offline, sync and recovery
- **AC-56** Local committed operation survives disconnection and restart.
- **AC-57** Failed upload leaves local record and outbox item intact.
- **AC-58** Retry/duplicate delivery does not duplicate sale/payment/movement/journal.
- **AC-59** Client marks event synced only after durable server acknowledgement.
- **AC-60** Financial/stock conflicts require explicit resolution.
- **AC-61** UI distinguishes offline/pending/syncing/synced/failed/conflict.
- **AC-62** Backup restore is demonstrated and linked records remain consistent.
- **AC-63** Customer export remains available after licence expiry/suspension/revocation.

## Licensing and vendor boundary
- **AC-64** Licence is manually issued and linked to customer business.
- **AC-65** Activation is online; local operation follows approved offline policy.
- **AC-66** Vendor cannot view customer sales/stock/finance by default.
- **AC-67** Exceptional support requires explicit customer authorization, scope, expiry and audit.
- **AC-68** Licence expiry/revocation does not delete data or block export.

## Milestone 1 documentation
- **AC-69** Functional requirements map to workflows and acceptance criteria.
- **AC-70** Roles and permission boundaries are explicit.
- **AC-71** MVP inclusions and deferrals are explicit.
- **AC-72** Open policies list options, impact and decision owner.
- **AC-73** Claude critical/high findings are resolved, rejected with reason or left as blocking decisions.
- **AC-74** Documents are mutually consistent and independently understandable.
- **AC-75** Owner explicitly approves Milestone 1 before Milestone 2 begins.