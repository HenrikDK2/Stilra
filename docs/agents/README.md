# AI agent instructions

Owner/launcher guide; exclude from worker context. Native entrypoints load [shared rules](SHARED.md) through [AGENTS.md](../../AGENTS.md). Default to [lead](LEAD.md); the lead must explicitly assign [worker](WORKER.md) when creating agents.

## Context and launch

Use [context retrieval](../development/context.md) to choose source paths, inspect costs, supply a packet and refresh it during the same task. Supply the deduplicated packet as instructions to an independent session. Lists and manifests do not prove reading; confirm delivery before reuse. New requests require fresh initialization. Load missing/changed guidance and recompute on scope expansion. Add explicit areas for cross-cutting work, especially `--area ui` for visual/interaction work.

Unmatched paths warn in every mode. CI requires every workspace component to have a route or explicit general classification. Retrieve exact reference data only when needed.

Codex reads AGENTS.md; [settings](../../.codex/config.toml) set compaction. Claude [imports it](../../CLAUDE.md); [settings](../../.claude/settings.json) set compaction. [Copilot](../../.github/copilot-instructions.md) links it; API launchers supply instructions.

## Task records

Clarify unresolved intent and priorities. Record scope, findings, evidence, coverage, exclusions, uncertainties, ranked opportunities, constraints, dependencies and verification criteria before implementation assignments.

For work subject to the [lead investigation gate](LEAD.md#investigation-before-delegation): refined → investigated → prioritized → planned → assigned → submitted → review → accepted. Revisions return to assigned; changed scope returns affected work to investigation. Read-only research supports the lead's investigation and does not authorize implementation.

Keep facts, assumptions, decisions, artifacts and checks distinct. Blocked pauses only dependent work. Lead owns decisions and integrated acceptance; workers choose implementation. Submission and passing checks are not acceptance.

## Isolation and compaction

Keep roles immutable; never fork lead history or share conversation/response IDs. Remove worker user-contact/delegation tools; restrict write scope. Workers return parent-directed SUBMITTED/BLOCKED records. Strict isolation requires excluding lead policies, owner guide, history and retrieval sources from worker mounts/tools, including Git history/remotes. Context filtering alone is not enforcement.

Target 300,000 active-context tokens or earlier safe runtime limit, not a working-context goal. Preserve role, authority, task record, blockers, review state and next actions; refresh changed guidance. Compaction grants no permissions or acceptance.

Use quiet execution and runtime status events. See [documentation](../development/documentation.md) and [checks](../development/checks.md). CI cannot establish comprehension, isolation or visual quality.
