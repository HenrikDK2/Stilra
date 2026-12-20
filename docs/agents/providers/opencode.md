# OpenCode setup

Run `check-harness` to verify provider shims, role tables and prompt paths. These settings apply to OpenCode. See [Codex sessions](openai.md#codex-sessions) for other host controls.

- **Permissions.** `.opencode/opencode.jsonc` sets shared shell, CPU cap and push restrictions. Role permissions further restrict tools. The lead and reviewers cannot edit. Scouts and researchers lack shell access.
- **Prompts.** Load shared rules first, shell rules for shell roles, then the role page. All worker variants use `roles/worker.md`. The lead also loads this page.
- **Claude Code.** The `.claude/CLAUDE.md` shim imports `AGENTS.md`.
- **Provider maps.** [Anthropic](anthropic.md), [OpenAI](openai.md), [Google](google.md).
- **Tool output.** OpenCode caps results at 400 lines or 8,000 bytes.
- **Harness plugin.** `stilra-compact` preserves the ten most recent tool turns and masks older bulky outputs in batches of five. It archives outputs under `target/agent-records/`, warns after three identical failing calls and logs steps under `target/agent-metrics/`. It requests compaction at 200,000 tokens including cache reads and writes.
