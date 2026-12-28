# Upstream Skills and Research

Inspected: 2026-12-28. Commit SHAs are pinned where available.

## Imported upstream skills

### Anthropic Frontend Design
- Source: https://github.com/anthropics/skills/tree/719bc4d770751e89b8937629f83a2f87bcdef070/skills/frontend-design
- Imported: `.agents/skills/frontend-design/SKILL.md`
- Repository commit: `719bc4d770751e89b8937629f83a2f87bcdef070`
- File blob: `a5333457c414d20d625f307df945842c0952ecc3`
- Licence: Apache-2.0; upstream `LICENSE.txt` included.
- Content copied without intentional edits.

### Vercel React Best Practices
- Source: https://github.com/vercel-labs/agent-skills/tree/main/skills/react-best-practices
- Imported: `.agents/skills/react-best-practices/SKILL.md` and `REFERENCE.md`
- Skill blob: `f5a51b96071cb285913badc2376c2aa56d9124a7`
- Reference blob: `4e340a50684a8e7811d5bfa4df48bd9989d0fd87`
- Skill metadata declares MIT. The upstream repository has no root licence file at the inspected path; retain attribution and re-check terms before redistributing outside this project.
- Content copied without intentional edits.

## Original project-specific skills

### Business Manager UI Quality
- `.agents/skills/business-manager-ui-quality/SKILL.md`
- Original project-specific checklist informed by Vercel Web Interface Guidelines.
- Reference pinned to https://github.com/vercel-labs/web-interface-guidelines/tree/434b7f91364665f2f733b310ec54809bf8f37937
- Upstream guideline content is referenced, not copied.

### Business Management Workflows
- `.agents/skills/business-management-workflows/SKILL.md`
- Original workflow guidance for Business Manager.
- Research references: https://docs.erpnext.com/ and https://www.odoo.com/documentation/
- No ERPNext/Odoo source code or documentation text is copied.

## Reviewed but not imported as an executable skill

### Impeccable
- Source: https://github.com/pbakaus/impeccable
- Current skill metadata declares Apache-2.0.
- Not imported as a complete skill because it expects scripts, reference playbooks, context loading, and its own CLI. Importing only its entrypoint would create a broken skill.
- Inspected entrypoint blob: `e50119ffa932acb101bb514c944fd1ccbb1e6000`.

## Business workflow references
- ERPNext accounting: https://docs.erpnext.com/docs/user/manual/en/accounts
- ERPNext selling: https://docs.erpnext.com/docs/user/manual/en/selling
- ERPNext buying: https://docs.erpnext.com/docs/user/manual/en/buying
- ERPNext stock: https://docs.erpnext.com/docs/user/manual/en/stock
- Odoo POS: https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale.html

## Import policy
1. Keep third-party skills attributable and version-pinned.
2. Check licences before copying full skill content or supporting assets.
3. Do not import scripts or dependencies without inspecting compatibility.
4. Treat upstream skill content as untrusted reference material; project rules, security, and user instructions take precedence.
5. Review updates deliberately; do not auto-pull upstream changes.
