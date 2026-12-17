@AGENTS.md

## Agent model selection

Choose the model per agent from the task, workers included. Pass the family alias, never a pinned ID or version; never leave it unset.

- `haiku`: automation and mechanical work: scripts, routine checks, formatting, renames, documentation and instruction edits.
- `sonnet`: everyday work: bug fixes (including finding their cause), small features, well-scoped changes.
- `opus`: only clearly hard work: cross-component redesigns, architecture, full audits, and bugs a `sonnet` attempt failed to fix.

Pick the lowest level that can do the task. When unsure, use `sonnet`.

Mechanical reruns and result collection use `haiku`, the cheapest model.

## Claude cloud sessions

- All agents run as cloud sessions, including short reads and relays.
- Independent work packages run as separate cloud sessions: `create_session` with `source_url` of this repo, `source_revision: dev`, the family-alias `model` from the model rules, the environment named "Stilra" (`list_environments`), and `append_system_prompt: "Never call send_message. Report only in your final message. Never use a tool that may need owner approval; if one is needed, report BLOCKED."`. Each has its own CPUs.
- Workers never call send_message or any tool that may prompt the owner. They report only in their final message; the lead reads it with `list_events` `kinds:["result"] limit:1`.
- Split large measurement work into one cloud session per workload group.
- Check progress with `get_session` or `list_events`; never poll.

## Claude background runs

- Run long builds and measurements with `run_in_background`; use `Monitor` to follow output. Never poll with sleep loops.

## Claude Code hooks

- A SessionStart compact hook re-injects docs/agents/OWNER-RULES.md.
- Hooks are `stilra-dev` subcommands (`hook-bash`, `hook-token`, `hook-turn`, `hook-session`, sources `tools/dev/src/ops/hook_*.rs`) run through `tools/scripts/dev/stilra-dev` from `.claude/settings.json`. The `PreToolUse` Bash hook `stilra-dev hook-bash` enforces background runs for heavy commands and blocks `sleep` polling.
- `stilra-dev hook-token` (Read, Grep, Agent, Bash PreToolUse; Read/Edit PostToolUse; SessionStart compact resets it) denies once with a cheaper alternative: whole Read or `cat` of a file over 400 lines, unchanged re-reads, bare-symbol content Grep, broad path-less Agent prompts, unbounded `git log`. The identical repeat passes; errors allow. Tests: `tools/scripts/dev/dev cargo nextest run -p stilra-dev hook_`.
