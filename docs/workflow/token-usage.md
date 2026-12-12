# Token usage — lookup only

Cut repeated context/calls, not evidence. Stable prefix; [routing](task-routing.md#context-budget), [maintenance](docs-maintenance.md#read-and-write-budgets). References: [prompt caching](https://code.claude.com/docs/en/prompt-caching), [costs](https://code.claude.com/docs/en/costs), [context-file evaluation](https://arxiv.org/abs/2602.11988).

## Measure
- `scripts/dev/transcript-stats DIR_OR_FILES...`: tier, cost, calls, first-call/tool tokens, refusals; one file gives flow. Unknown prices: `--price TIER=in,out,read,write`. Claude: `~/.claude/projects/<slug>/*.jsonl`.
- `scripts/dev/token-ledger ledger|summary|audit|replay|validate|guards FILES...`: content-free Claude/Codex (`~/.codex/sessions/**/rollout-*.jsonl`). audit ranks savings; replay `--lever SPEC` estimates cost; guards reports rereads, retries, refusals, first-merge rates. Skip resume duplicates unless `--raw`.
- Paired accepted-task trials per maintenance; savings/replay don't prove quality.

## Keep the cached prefix stable
- Tool definitions/model/system prompt changes invalidate prefix; batch settings/rule edits. Keep model/fast mode stable unless a task change justifies it. Changing state in messages; AGENTS.md loads on start/reset/compact.
- Remeasure first-call context after settings/skills/MCP changes. Cache life varies. Archive per lead rules; compact or rotate when useful, not solely for a token metric.

## Reduce calls and resident context
- Batch `explore`/`read FILE:A-B FILE2:C-D`; manifests only for retained exact text. Target ≤2 KB/result; raw logs local, return errors/metrics/paths. Never truncate required contracts/failure evidence.
- [Digest hook](hooks.md): fields needed for lead decisions, raw results `.target/lead/tool-results/`. Prefer direct edits or scoped scripts; inspect the full diff and validate changes. Worker messages target ≤600 B, never omit needed facts; status via trailers; `crossSessionInbound: hold` delays delivery until read.
- Choose effort by risk. Compact/rotate at a safe checkpoint if useful; retain owner directives, SHA, scope, acceptance, evidence/open asks. Reload role/task and required contracts; discard stale retained-context manifests. Delegate large lookup only when authorized and cheaper; lead retains acceptance.

## Providers
- Claude: `.claude/settings.json` `bashOutputMaxChars` (16K, persists larger output), `includeGitInstructions: false`; bare tool/Agent denies can remove schema. Never deny remote tools in lead.md, ReadNotifications, SendUserFile, AskUserQuestion, ToolSearch, Skill, ListSkills, TaskStop or Agent(Explore|general-purpose|web-fetch). Probe `claude -p --output-format stream-json --verbose --settings FILE`.
- Codex: `.codex/config.toml` `tool_output_token_limit` truncates without file; keep web_search/view_image, bundled skills disabled. Do not lower limits without evidence.

## Not worth it
Unproven compression, briefs losing intent, cheaper models without equivalent acceptance gates, dropped gates/independent acceptance, merging tasks just to save startup, automatic command truncation, sub-leads.
