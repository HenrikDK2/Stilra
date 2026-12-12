# Hooks

Hooks: `stilra-dev hook <name>` (`tools/dev/src/hooks/`), via `scripts/hooks/run.sh <name>` in `.claude/settings.json`/`.codex/config.toml` (canonical names/config). Launcher rebuilds stale tool. No usable binary after build failure: role prompt/tool guards fail closed, shell push guard still applies; others warn. `just test-hooks`.

| Rule | Test (`tools/dev/tests/`) |
|---|---|
| Only the lead pushes to main/refactor (also with the tool absent) | `hooks_bash::push_guard_*`, `hooks_launcher::*` |
| Heredoc that writes a file is blocked | `hooks_bash::heredoc_*` |
| Polling, loud cargo, raw nix cargo, backtick text, unpathed commit, long reads, big output, multi-source cat, large git listings | `hooks_bash::token_guard_*` |
| Worker message over 600 B | `hooks_state::message_guard_*` |
| Stale or unpushed session revisions, dispatch fields | `hooks_state::session_guard_*` |
| Worker/lead stop without handoff or open work | `hooks_worker_stop::worker_stop_guard_*`, `hooks_state::lead_stop_guard_*` |
| Merge check, result digest, compact focus, reload | `hooks_state::lead_merge_check_*`, `compact_and_reload_*`, `hooks_digest::digest_*` |

## Role delivery
Claude/Codex: SessionStart, UserPromptSubmit, PreToolUse. Fresh unassigned selects role on first prompt; assigned worker at startup. Explicit role ("you are the lead", "role: worker") selects rules, delegated branch/brief stays worker. "Fix tasks in handoff": first open task only. Solo: worker core + single-agent rules, no cloud/lead. Resume/compact/clear reload role. Session hashes in `.target/agent-context/`, no prompt/source text. Reinject only changed rules/task, independently. Stale/missing delivery denies tool with required text; read then retry. No authority change; branch/approval guards remain. Requires trusted enabled hooks; proves delivery, not comprehension. [Claude hooks](https://code.claude.com/docs/en/hooks), [Codex hooks](https://learn.chatgpt.com/docs/hooks).
