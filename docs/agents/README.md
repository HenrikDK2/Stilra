# AI agent instructions

Owner/launcher guide; exclude from worker context. Native entrypoints load [shared rules](SHARED.md) through [AGENTS.md](../../AGENTS.md). Default to [lead](LEAD.md); the lead must explicitly assign [worker](WORKER.md) when creating agents.

## Context and launch

```sh
just agent-context worker --list packages/file-manager/files/src
just agent-context worker --area ui packages/file-manager/files/src
```

Supply the deduplicated packet as instructions to an independent session. List mode does not prove reading. `--explain` reports selection reasons, sizes and content fingerprints; unmatched paths warn in every mode. CI requires every workspace component to have a route or explicit general classification. Load missing/changed guidance; recompute on scope expansion. Add explicit areas for cross-cutting work. Retrieve exact reference data only when needed; `just layout WORD` locates source.

Codex reads AGENTS.md; [settings](../../.codex/config.toml) set compaction. Claude [imports it](../../CLAUDE.md); [settings](../../.claude/settings.json) set compaction. [Copilot](../../.github/copilot-instructions.md) links it; API launchers supply instructions.

## Task records

For substantial plans, clarify owner intent and priorities before settling scope. Record intent, bounded paths/areas, criteria, constraints, dependencies and evidence. Lead resolves decisions; workers choose implementation. States: refined → assigned → submitted → review → accepted; revisions return to assigned. Blocked pauses only dependent work. Keep facts, assumptions, decisions, scope changes, artifacts and checks distinct. Acceptance is lead-owned and requires integrated results; passing checks alone is insufficient.

## Isolation and compaction

Keep roles immutable; never fork lead history or share conversation/response IDs. Remove worker user-contact/delegation tools; restrict write scope. Workers return parent-directed SUBMITTED/BLOCKED records. Strict isolation requires excluding lead policies, owner guide, history and retrieval sources from worker mounts/tools, including Git history/remotes. Context filtering alone is not enforcement.

Target 300,000 active-context tokens or earlier safe runtime limit, not a working-context goal. Preserve role, authority, task record, blockers, review state and next actions; refresh changed guidance. Compaction grants no permissions or acceptance.

Use quiet execution and runtime status events. See [documentation](../development/documentation.md) and [checks](../development/checks.md). CI cannot establish comprehension, isolation or visual quality.
