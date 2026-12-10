# Hooks

Every hook is Rust: `stilra-dev hook <name>` (`tools/dev/src/hooks/`; names: `token-guard`, `no-heredoc-patch`, `integration-push-guard`, `message-size-guard`, `session-revision-guard`, `result-digest`, `lead-merge-check`, `lead-stop-guard`, `worker-stop-guard`, `compact-focus`, `reload-instructions`), called through `scripts/hooks/run.sh <name>` from `.claude/settings.json` and `.codex/config.toml`. The launcher rebuilds the tool when stale. If it cannot build, it enforces only the push guard (rule copied from the hook) and warns on every other hook. Tests: `just test-hooks`.

| Rule | Test (`tools/dev/tests/`) |
|---|---|
| Only the lead pushes to main/refactor (also with the tool absent) | `hooks_bash::push_guard_*`, `hooks_launcher::*` |
| Heredoc that writes a file is blocked | `hooks_bash::heredoc_*` |
| Polling, loud cargo, raw nix cargo, backtick text, unpathed commit, long reads, big output, multi-source cat, large git listings | `hooks_bash::token_guard_*` |
| Worker message over 600 B | `hooks_state::message_guard_*` |
| Stale or unpushed session revisions, dispatch fields | `hooks_state::session_guard_*` |
| Worker/lead stop without handoff or open work | `hooks_worker_stop::worker_stop_guard_*`, `hooks_state::lead_stop_guard_*` |
| Merge check, result digest, compact focus, reload | `hooks_state::lead_merge_check_*`, `compact_and_reload_*`, `hooks_digest::digest_*` |
