# OpenCode setup

The gate fails Markdown >20 words in `.opencode/` or `.claude/`.

- **Permissions & prompts (`.opencode/opencode.jsonc`):** shared shell/CPU-cap/push deny rules live in top-level `permissions`; agents add role overrides only. Each agent's `system` prepends `rules/shared.md`, `rules/shared-shell.md` (shell roles), then `roles/<role>.md`.
- **Claude Code:** `.claude/CLAUDE.md` -> `@../AGENTS.md` (which links `docs/agents/rules/shared.md`).
- **Provider maps:** [Anthropic](anthropic.md), [OpenAI](openai.md), [Google](google.md) (config-only).
- **Harness plugin (`.opencode/compact/`, id `stilra-compact`):** applies cache-quantized observation masking (>10 tool turns, 5-turn quantum), archives full tool outputs to `target/agent-records/`, stops 3x identical failing loops, logs telemetry to `target/agent-metrics/steps.jsonl`, and compacts at `THRESHOLD = 200_000`.
