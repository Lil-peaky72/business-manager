---
name: business-manager-ui-quality
description: Review Business Manager interfaces for accessibility, interaction quality, responsive behavior, desktop usability, localization, and operational clarity.
---

# Business Manager UI Quality Review

Use this skill when creating or reviewing any Business Manager screen, component, form, table, report, dashboard, or workflow.

## Review order
1. Identify the user's role and operational job: owner, manager, cashier/seller, stock controller, accountant, or administrator.
2. Inspect the existing UI, patterns, copy, and behavior before proposing changes.
3. Review keyboard access, focus visibility, semantic controls, labels, contrast, readable density, and assistive-technology feedback.
4. Review loading, empty, error, offline, syncing, conflict, success, and permission-denied states.
5. Test realistic data volumes, long names, large monetary values, narrow windows, Windows scaling, and keyboard-only use.
6. Check destructive actions for confirmation or undo, and protect unsaved work.
7. Verify the rendered result at actual target sizes before claiming visual QA.

## Desktop-first operating interface
- Optimize common daily work on Windows desktop while remaining usable on smaller laptop screens and supported mobile views.
- Favor stable navigation, clear page titles, visible business/branch context, and predictable back behavior.
- Use tables for dense operational records when sorting, filtering, selection, and keyboard navigation help.
- Keep primary actions obvious and secondary actions quiet; avoid decorative cards and excessive dashboard chrome.
- Use tabular numerals for money, quantities, and comparisons.
- Provide search, filters, date ranges, and pagination or virtualization for large datasets.
- Use explicit statuses such as Draft, Posted, Paid, Part-paid, Overdue, Voided, Pending sync, Sync failed, and Conflict.
- Never rely on color alone to communicate status.

## Offline and operational states
- Offline and ready: safe local actions remain available.
- Pending sync: explain that the record is saved locally and waiting to sync.
- Syncing: communicate progress without blocking unrelated local work.
- Sync failed: preserve the record and provide retry guidance.
- Conflict: explain the difference and require safe resolution; never silently overwrite.
- Permission denied: explain the required role or approval.
- License issue: explain activation/validation without deleting customer data or unexpectedly locking local work.

## Forms and records
- Use labels, examples, field-level validation, and preserve entered values after errors.
- Validate money, quantity, dates, tax, discounts, and references at input boundaries.
- Make units and currency visible; format locale-aware.
- Distinguish draft from posted/committed transactions.
- Confirm irreversible actions and preserve audit history.

## Accessibility baseline
- Use semantic buttons for actions and links for navigation.
- Give icon-only controls accessible names.
- Ensure visible keyboard focus and logical tab order.
- Support keyboard alternatives for drag, swipe, and pointer-only actions.
- Respect reduced motion; animate purposeful state changes only.
- Avoid tiny targets, hover-only functionality, and focus hidden behind overlays.
- Handle long text and empty collections without clipping or broken layouts.

## Source reference
Original Business Manager adaptation informed by Vercel Web Interface Guidelines:
https://github.com/vercel-labs/web-interface-guidelines/tree/434b7f91364665f2f733b310ec54809bf8f37937
The upstream guideline file is referenced, not copied.
