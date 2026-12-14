# Agent workflow

Owner/launcher guide; do not include it in routine worker context. Project entrypoints load [shared rules](../../AGENTS.md), while the launcher supplies exactly one role. [Lead policy](agents/LEAD.md) and [worker policy](agents/WORKER.md) remain separate.

## Context before code

Run from the [development environment](dev-shell.md):

```sh
just agent-context worker --list packages/file-manager/files/src
just agent-context worker --area ui packages/file-manager/files/src
just agent-context lead --area general
```

The first command lists required sources; it does not prove they were read. The other commands emit their contents as a single Markdown packet. Supply that packet to a fresh session as instructions, followed by its bounded assignment. Native sessions that already loaded shared rules use the list and read only missing sources. Do not append duplicate policies to history.

Every packet includes shared rules, one role, coding style, component boundaries, and check guidance. Path routes add the relevant architecture, design, and behavior contracts. Explicit areas cover intent that paths cannot reveal:

| Area | Guidance |
| --- | --- |
| `general` | Architecture and project orientation |
| `ui` | Design language, shared widgets, interaction contracts |
| `rendering`, `input` | Rendering/display/backends or input/windowing |
| `session`, `config` | Session lifecycle, security, configuration |
| `performance` | Profiling, diagnosis, measurement |
| `dependencies` | Dependency boundaries and registration |
| `testing`, `tooling`, `nix` | Journeys, development tools, packaging |

Use affected paths plus explicit areas. For visual or interaction changes, include `--area ui` even if the source path looks unrelated. For cross-cutting work, select all affected areas. Unknown roles/areas, unsafe paths, and missing required documents fail before any packet is printed. The loader deduplicates documents and excludes the other role. It does not interpret code to discover every semantic dependency: add task-specific references when needed.

## Runtime integration

| Runtime | Entry point |
| --- | --- |
| Codex | Root `AGENTS.md`; project [.codex/config.toml](../../.codex/config.toml) sets the compaction target in trusted projects |
| Claude Code | [CLAUDE.md](../../CLAUDE.md) imports shared rules; [.claude/settings.json](../../.claude/settings.json) sets the supported compaction target |
| Copilot | [.github/copilot-instructions.md](../../.github/copilot-instructions.md) points to shared rules |
| OpenAI/other API or launcher | Supply the context packet as instructions to an independent agent session; re-supply instructions when the provider requires it |

The launcher assigns immutable roles, passes task-specific tools, and never forks lead history or shares response/conversation IDs with workers. Remove worker user-contact/delegation capabilities. Workers return only parent-directed SUBMITTED/BLOCKED records. The lead resolves routine uncertainty internally and asks only for necessary user input, with a recommendation. Review actual artifacts, return concrete corrections, and repeat until accepted; a worker cannot accept its own work. If progress is blocked, retain the gaps and change approach within authorization.

Derive running/reviewing/revising/blocked/accepted status from existing runtime events. Suppress narration before generation; filtering generated chatter saves no generation tokens. Use artifact/status delivery, concise direct answers, and minimal mandatory platform notices. Do not generate routine progress or final recaps.

The loader separates emitted context, not filesystem permissions. For strict confidentiality, the controller must keep lead-only policies, this guide, history, and retrieval sources outside worker-readable mounts and tools, including Git history/remotes. A shared full checkout is not that boundary. No repository file can enforce permissions or disable UI messages in an unrelated hosted service.

## Compaction

Target 300,000 active-context tokens independently per agent; use the earlier safe model/provider limit, retaining output/tool headroom. Native settings can be overridden and require runtime verification. For OpenAI Responses, set `context_management: [{"type":"compaction","compact_threshold":300000}]` on each supported request, replacing the threshold with the validated earlier limit when needed. Other adapters use their supported compaction mechanism; do not estimate active context from generated prose.

Preserve role, authorization, intent/criteria, decisions, task/artifact revision, blockers, unsuccessful approaches, documentation and check status, and communication mode outside lossy summaries. Reload only the same role. Compaction cannot clear unanswered questions, approve work, or restart narration. Hosted chat thresholds are not controlled by these files.

References: [Codex configuration](https://learn.chatgpt.com/docs/config-file/config-reference), [Claude Code compaction](https://code.claude.com/docs/en/model-config#context-window-and-auto-compaction), [OpenAI compaction](https://developers.openai.com/api/docs/guides/compaction).

## Gates

`just tool check-agent-context` validates all routed documents and native entrypoints; `just check-docs` includes this validation when agent policies are present. `just tool check-docs-sync` rejects code/build/config/test changes without an accompanying project-documentation update. It compares with the merge base of `main` or `origin/main`; if neither is available, supply `--base REF`. CI supplies the base commit explicitly. This detects missing documentation, not semantic relevance; the lead must review that mapping and actual check results before acceptance.

The agent-policy CI job runs shared-tool unit tests and focused dev-tool/context/documentation regressions, formatting/Clippy, context validation, documentation links, and documentation synchronization. Full tooling/advisory and product suites remain in the existing Nix-backed workflow. These checks verify repository integration; they do not prove model comprehension, runtime permission isolation, or visual quality.
