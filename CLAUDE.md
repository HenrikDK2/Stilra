@AGENTS.md

## Agent model selection

Choose the model per agent from the task, workers included. Pass the family alias, never a pinned ID or version; never leave it unset.

- `haiku`: automation and mechanical work: scripts, routine checks, formatting, renames, documentation and instruction edits.
- `sonnet`: everyday work: bug fixes (including finding their cause), small features, well-scoped changes.
- `opus`: only clearly hard work: cross-component redesigns, architecture, full audits, and bugs a `sonnet` attempt failed to fix.

Pick the lowest level that can do the task. When unsure, use `sonnet`.

Mechanical reruns and result collection use `haiku`, the cheapest model.

## Claude cloud sessions

- Independent work packages run as separate cloud sessions: `create_session` with `source_url` of this repo, `source_revision: dev`, the family-alias `model` from the model rules, and the environment named "Stilra" (`list_environments`). Each has its own CPUs, and each `create_session` also passes `extra_allowed_tools: ["mcp__claude-code-remote__send_message"]` so workers can report to the lead without prompts.
- `extra_allowed_tools` only carries tools the lead session itself has pre-approved.
- Split large measurement work into one cloud session per workload group.
- Check progress with `get_session` or `list_events`; never poll.

## Claude background runs

- Run long builds and measurements with `run_in_background`; use `Monitor` to follow output. Never poll with sleep loops.

## Claude Code hooks

- A SessionStart compact hook re-injects docs/agents/OWNER-RULES.md.
- The `PreToolUse` Bash hook `.claude/hooks/bash-guard.py` enforces background runs for heavy commands and blocks `sleep` polling.
- `.claude/hooks/token-guard.py` (Read, Grep, Agent, Bash PreToolUse; Read/Edit PostToolUse; SessionStart compact resets it) denies once with a cheaper alternative: whole Read or `cat` of a file over 400 lines, unchanged re-reads, bare-symbol content Grep, broad path-less Agent prompts, unbounded `git log`. The identical repeat passes; errors allow. Tests: `python3 -I .claude/hooks/token_guard_test.py`.
