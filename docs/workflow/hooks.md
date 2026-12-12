# Hooks

Every hook is Rust: `stilra-dev hook <name>` (`tools/dev/src/hooks/`; names: `token-guard`, `no-heredoc-patch`, `integration-push-guard`, `message-size-guard`, `session-revision-guard`, `result-digest`, `lead-merge-check`, `lead-stop-guard`, `worker-stop-guard`, `compact-focus`, `reload-instructions`, `role-prompt`, `role-guard`), called through `scripts/hooks/run.sh <name>` from `.claude/settings.json` and `.codex/config.toml`. The launcher rebuilds the tool when stale. If it cannot build, the role prompt/tool guards fail closed when no usable binary exists; the shell push guard still applies. Other hooks warn. Tests: `just test-hooks`.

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
Claude and Codex run SessionStart, UserPromptSubmit and PreToolUse. Fresh unassigned sessions select on first prompt; assigned workers load at startup. Direct assignments (e.g. "you are the lead", "role: worker") select rules; delegated branches/briefs remain worker. "Fix tasks in handoff" loads the first open task, not the queue. Solo receives worker core + single-agent rules, not cloud delegation or lead rules. Resume/compact/clear reload current role. Session-scoped content hashes under `.target/agent-context/` store no prompts or source text. Unchanged rules/task are not re-injected; changed task alone does not repeat rules. A stale/missing delivery denies the tool with required text; retry after reading. No new authority: existing branch/approval guards remain. Trusted enabled hooks are required; delivery is enforceable, comprehension is not. References: [Claude hooks](https://code.claude.com/docs/en/hooks), [Codex hooks](https://learn.chatgpt.com/docs/hooks).
