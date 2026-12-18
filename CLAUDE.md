@AGENTS.md

## Agent model selection

Choose the model per agent from the task, workers included. Pass the family alias, never a pinned ID or version; never leave it unset.

- `haiku`: mechanical edits (renames, formatting, reruns, result collection); the brief spells out the exact edit.
- `sonnet`: everyday work: bug fixes (including finding their cause), small features, build config, measurement, CI and doc work.
- `opus`: only design, cross-component or architecture work, and research reports.

Pick the lowest level that can do the task. When unsure, use `sonnet`.

## Claude cloud sessions

- All agents run as cloud sessions, including short reads and relays.
- Independent work packages run as separate cloud sessions: `create_session` with `source_url` of this repo, `source_revision: dev`, the family-alias `model` from the model rules, the environment named "Stilra" (`list_environments`), and `append_system_prompt: "Report to the lead session <LEAD_SESSION_ID> with send_message (one call, at most 5 lines) when you push, finish or are BLOCKED; repeat it in your final message; use send_message for nothing else. Never use a tool that may need owner approval; if one is needed, report BLOCKED."`. The lead fills in its own session id (`get_session`). Each has its own CPUs.
- Workers message the lead with send_message on PUSHED, DONE or BLOCKED and repeat it in their final message; they never use a tool that may prompt the owner. The lead acts on each message as it arrives.
- Split large measurement work into one cloud session per workload group.
- Check progress with `get_session` or `list_events`; never poll.

## Claude background runs

- Run long builds and measurements with `run_in_background`; use `Monitor` to follow output. Never poll with sleep loops.

## Claude Code hooks

- A SessionStart compact hook re-injects docs/agents/OWNER-RULES.md.
- Hooks are `stilra-dev` subcommands (`hook-pre`, `hook-bash`, `hook-token`, `hook-turn`, `hook-session`, sources `tools/dev/src/ops/hook_*.rs`) run through `tools/scripts/dev/hook` from `.claude/settings.json`. A denial costs a whole model round trip, so hooks rewrite instead of deny wherever the intent survives: `permissionDecision: "allow"` + `updatedInput` + a one-line `additionalContext` (`hook_fix.rs`).
- Rewritten: raw reads at a Bash segment start (`grep`, `rg`, `find`, `head`, `tail`, `cat`, `sed -n`, `awk`, `ls -R`) become `tools/scripts/dev/q bash -c ...` (a leading `cd X &&` stays outside); `cat` of one or more files (also `cat X | head -N`, behind any `cd X &&`/`cd X ;`) becomes one bounded read of at most 400 lines in total (`tail -n +1 A B | head -n 400`), `sed -n 'A,$p'` ranges over 400 lines are clamped, and a repeated Bash `cat` of unchanged files becomes an "unchanged since last read" notice (the identical repeat passes); a whole Read of a file over 400 lines gets `limit: 400`; a bare-symbol content Grep gets `head_limit: 40`; quiet `git fetch|show|diff`.
- Still denied (no rewrite keeps the intent): heavy foreground commands, bare cargo, job limits, `sleep` polling, unbounded `git log` and broad Agent prompts (once), unchanged re-reads (once), raw reads that need shell state (`cd ;`, `export`, `tail -f`). The identical repeat of a once-denial passes; errors allow.
- Tests: `tools/scripts/dev/dev cargo nextest run -p stilra-dev hook_`.
