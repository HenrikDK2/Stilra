# Hooks

Hooks: `stilra-dev hook <name>` (`tools/dev/src/hooks/`), via `scripts/hooks/run.sh <name>` in `.claude/settings.json`/`.codex/config.toml` (canonical config). Launcher rebuilds stale tool. Build fails with no usable binary: role prompt/tool guards fail closed; shell push guard still runs, others warn. `just test-hooks`.

| Rule | Test (`tools/dev/tests/`) |
|---|---|
| Only the lead pushes to main/refactor (also with the tool absent) | `hooks_bash::push_guard_*`, `hooks_launcher::*` |
| Scripted edits allowed; legacy heredoc hook passes | `hooks_bash::heredoc_*` |
| Polling, loud cargo, raw nix cargo, backtick text, unpathed commit, long reads, big output, large git listings (small batched reads allowed) | `hooks_bash::token_guard_*` |
| Worker message over 600 B gets advice, never denied | `hooks_state::message_guard_*` |
| Stale/unpushed revisions, explicit model and adaptive effort, dispatch fields | `hooks_state::session_guard_*` |
| Worker/lead stop without handoff or open work | `hooks_worker_stop::worker_stop_guard_*`, `hooks_state::lead_stop_guard_*` |
| Merge check, result digest, compact focus, reload | `hooks_state::lead_merge_check_*`, `compact_and_reload_*`, `hooks_digest::digest_*` |

## Role delivery
Claude/Codex: SessionStart, UserPromptSubmit, PreToolUse. Unassigned: role on first prompt; assigned worker: startup. Explicit role ("you are the lead", "role: worker") selects rules; delegated branch/brief stays worker. "Fix tasks in handoff": first open task only. Solo: worker core + single-agent rules, no cloud/lead. Resume/compact/clear reload role. Session hashes in `.target/agent-context/`, no prompts/source. Reload changed rules/task separately. Missing/stale delivery denies tool with required text; read then retry. Branch/approval guards stay. Needs trusted enabled hooks; proves delivery, not understanding. [Claude hooks](https://code.claude.com/docs/en/hooks), [Codex hooks](https://learn.chatgpt.com/docs/hooks).

## Lead coordination commands
Lookup before using; lead authorization and gates still apply.
- `scripts/dev/lead-event "<line>"` (or `--file -`): append `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff, `--sync` refreshes Workers.
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators: `orchestrate wait BRANCH...` (`listen=wait`). Poll `scripts/dev/orchestrate run` while tasks live.
- `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag per branch): FIFO, conflict/Perf-doc check, scratch squash, `gate --changed`, gated push; `--status` lists queue. Plain multi-merge: one gate, bisect failure.
