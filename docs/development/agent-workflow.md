# Agent workflow

Owner/launcher guide; exclude it from worker context. Native entrypoints load [shared rules](../../AGENTS.md). Assign exactly one role: [lead](agents/LEAD.md) or [worker](agents/WORKER.md).

## Context before code

```sh
just agent-context worker --list packages/file-manager/files/src
just agent-context worker --area ui packages/file-manager/files/src
```

`--list` names required sources; it does not prove they were read. The second command emits a deduplicated packet. Supply it as instructions to an independent session with a bounded assignment. Reuse unchanged context; load only missing sources.

Use affected paths and explicit areas. Add `--area ui` for visual/interaction work. Missing guidance, unsafe paths and unknown roles/areas fail before output. Read precise reference data only when the task needs it; `just layout WORD` finds source locations without loading the complete map.

## Runtime integration

- Codex reads `AGENTS.md`; [configuration](../../.codex/config.toml) sets its trusted-project compaction target.
- Claude imports it through [CLAUDE.md](../../CLAUDE.md); [settings](../../.claude/settings.json) set compaction.
- [Copilot](../../.github/copilot-instructions.md) links to the shared rules. API launchers must supply the packet as instructions.

Keep roles immutable. Never fork lead history or share conversation/response IDs with workers. Remove worker user-contact/delegation tools. Workers return parent-directed SUBMITTED/BLOCKED records; leads review artifacts and resolve gaps before acceptance.

Use runtime status events and quiet execution; omit routine narration. Context separation does not restrict filesystem access. Strict isolation requires excluding lead policies, this guide, history and retrieval sources from worker mounts/tools, including Git history/remotes.

## Compaction

Target 300,000 active-context tokens or the earlier safe provider limit, leaving output/tool headroom. Verify runtime settings; repository files cannot control hosted services. Preserve role, intent, authorization, decisions, artifacts, blockers, review/check status and next actions. Reload the same role; compaction grants no approval or permissions.

## Gates

Follow [documentation maintenance](documentation.md). [Checks](checks.md) validate required context, links and documentation updates. The lead still reviews relevance and actual results; CI does not prove model comprehension, permission isolation or visual quality.
