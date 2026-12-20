# Self-auditing docs

Run with `runner` + `reviewer-docs` after workflow changes, when any page hits 340 words, or at milestones.

## Standards
- **Single source of truth:** each rule, threshold, rate, or checklist item has one home; link instead of repeating.
- **Separation:** all agent instructions live under `docs/agents/` (`rules/`, `roles/`, `checklists/`, `providers/`); user guides, development docs, contracts, and references live under `docs/`.
- **Word budget:** gate warns at 340 words and fails above 400 (target <=250). Compress or extract a focused sibling page at 340; never cram or invent abbreviations.
- **Reject cap:** keep [rejects](../checklists/rejects.md) <=15 cross-cutting items; graduate repeated domain items into their domain checklist or [quality gates](../../development/quality-gates.md).
- **Rules only:** agent docs contain timeless rules and mappings only — forbid stakeholder labels, approval notes, verification dates, or references to who requested or made changes.

## Five-point audit
1. **Word caps:** flag any `.md` >=340 words (except `docs/reference/`).
2. **Duplicates:** grep `docs/agents/roles/` and `providers/` for repeated rules; move shared rules to `rules/`.
3. **Number parity:** compare [OpenCode limits](../providers/opencode.md), plugin behavior and configured effort defaults against `.opencode/`. Check other hosts separately.
4. **Config parity:** confirm every role in [agent guide](../README.md) matches `.opencode/opencode.jsonc` and all three `providers/*.md` tables, and every `{file:...}` path resolves.
5. **Reachability & rules only:** confirm 0 broken links, 100% reachability from `docs/README.md`, and no stakeholder labels, approval notes, dates, or attribution.
