# Token usage — lookup only

Cut repeated reads/calls, not evidence. [Routing](task-routing.md#context-budget), [maintenance](docs-maintenance.md#read-and-write-budgets). References: [caching](https://code.claude.com/docs/en/prompt-caching), [costs](https://code.claude.com/docs/en/costs), [context-file evaluation](https://arxiv.org/abs/2602.11988).

## Measure
- `scripts/dev/transcript-stats DIR_OR_FILES...`: tier, cost, calls, first-call/tool tokens, refusals; one file gives flow. Unknown prices: `--price TIER=in,out,read,write`. Claude: `~/.claude/projects/<slug>/*.jsonl`.
- `scripts/dev/token-ledger ledger|summary|audit|replay|validate|guards FILES...`: content-free Claude/Codex (~/.codex/sessions/**/rollout-*.jsonl). audit ranks savings; replay --lever SPEC estimates cost; guards reports rereads, retries, refusals, first-merge rates. Skip resume duplicates unless --raw.
- Paired accepted-task trials per maintenance; savings/replay alone don't prove quality.

## Keep the cached prefix stable
Tool/model/system changes invalidate prefix; batch settings/rule edits. Stable model/fast mode unless task justifies change. Changing state in messages; AGENTS loads on start/reset/compact. Remeasure first-call context after settings/skills/MCP changes. Cache life varies. Archive per lead rules; compact/rotate for usefulness, not metric alone.

## Reduce calls and resident context
- Batch explore/read ranges; manifests only for retained exact text. Target ≤2 KB/result; raw logs local, errors/metrics/paths returned. Never truncate required contracts/failure evidence.
- [Digest hook](hooks.md): lead decision fields; raw results .target/lead/tool-results/. Scoped scripts/edits, inspect diff, validate. Worker messages ≤600 B target; keep necessary facts. Status trailers; crossSessionInbound: hold delays delivery until read.
- Effort by risk; checkpoint before compaction/rotation. Retain owner directives, SHA, scope, acceptance, evidence/open asks. Reload role/task/contracts, discard stale manifests. Delegate large lookup only when authorized/cheaper; lead retains acceptance.

## Providers
- Claude: .claude/settings.json bashOutputMaxChars (16K, persists larger output), includeGitInstructions: false; bare tool/Agent denies can remove schema. Never deny remote tools in lead.md, ReadNotifications, SendUserFile, AskUserQuestion, ToolSearch, Skill, ListSkills, TaskStop or Agent(Explore|general-purpose|web-fetch). Probe `claude -p --output-format stream-json --verbose --settings FILE`.
- Codex: .codex/config.toml tool_output_token_limit truncates without file; keep web_search/view_image, bundled skills disabled. Don't lower limits without evidence.

## Not worth it
Unproven compression, lost brief intent, cheaper models without equivalent acceptance, dropped gates/review, merging tasks just to save startup, automatic truncation, sub-leads.
