# Development log

Record internal-only code changes here when no behavior/API/configuration guide needs revision. Each entry names the purpose, affected area, documentation, and verification. Public changes also update their relevant guides.

## 2026-12-14 — Agent guidance integration

- Added compact shared and separate lead/worker policies, native entrypoints, and per-agent compaction targets.
- Added scoped context assembly using existing design, behavior, architecture, and code-style contracts; missing guidance fails before output.
- Added role/context validation and a code-to-documentation presence gate, with focused tooling regression coverage and CI.
- Updated root layout guards for only the required native instruction/configuration entrypoints. Product behavior is unchanged.
- Verification commands and scope are documented in [checks](checks.md) and the [agent workflow](agent-workflow.md); CI records actual results. Model comprehension, hosted settings, and visual acceptance remain runtime/reviewer responsibilities.
