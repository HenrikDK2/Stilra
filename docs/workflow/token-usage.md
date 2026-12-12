# Token usage — lookup only

Reduce repeated context/calls, not evidence. Stable prefix; [routing](task-routing.md#context-budget), [maintenance](docs-maintenance.md#read-and-write-budgets). References: [prompt caching](https://code.claude.com/docs/en/prompt-caching), [costs](https://code.claude.com/docs/en/costs), [context-file evaluation](https://arxiv.org/abs/2602.11988).

## Measure
- `scripts/dev/transcript-stats DIR_OR_FILES...`: tier, cost, calls, first-call/tool tokens, refusals; one file gives flow. Unknown prices: `--price TIER=in,out,read,write`. Claude: `~/.claude/projects/<slug>/*.jsonl`.
- `scripts/dev/token-ledger ledger|summary|audit|replay|validate|guards FILES...`: content-free Claude/Codex (`~/.codex/sessions/**/rollout-*.jsonl`). audit ranks savings; replay `--lever SPEC` estimates cost; guards reports rereads, retries, refusals, first-merge rates. Resume duplicates excluded unless `--raw`.
- Paired accepted-task trials per maintenance; token savings/replay alone don't prove quality.

## Keep the cached prefix stable
- Tool definitions/model/system prompt changes invalidate prefix; batch settings/instruction edits. Never switch model/fast mode mid-session. Volatile state in messages; AGENTS.md loads on start/reset/compact.
- Remeasure first-call context after settings/skills/MCP changes. Cache life varies. Archive per lead rules, never just to reduce owner's 300K window.

## Reduce calls and resident context
- Batch `explore`/`read FILE:A-B FILE2:C-D`; manifests only for retained exact bodies. Target ≤2 KB/result; raw logs local, return errors/metrics/paths. Never truncate required contracts/failure evidence.
- [Digest hook](hooks.md): lead-relevant fields, raw results `.target/lead/tool-results/`; keep fields aligned with decisions. Bound refusals; Write/Edit, no heredoc. Worker messages ≤600 B; status via trailers; `crossSessionInbound: hold` delays delivery until read.
- No early handoff/rotation/compaction or lower effort. Compact only at task boundaries under owner policy; retain decisions/SHA/open asks. Delegate large lookup only when authorized and cheaper; lead retains acceptance.

## Providers
- Claude: `.claude/settings.json` `bashOutputMaxChars` (16K, persists larger output), `includeGitInstructions: false`; bare tool/Agent denies can remove schema. Never deny remote tools in lead.md, ReadNotifications, SendUserFile, AskUserQuestion, ToolSearch, Skill, ListSkills, TaskStop or Agent(Explore|general-purpose|web-fetch). Probe `claude -p --output-format stream-json --verbose --settings FILE`.
- Codex: `.codex/config.toml` `tool_output_token_limit` truncates without file; keep web_search/view_image, bundled skills disabled. Do not lower limits without evidence.

## Not worth it
Unmeasured compression proxies, intent-losing briefs, cheaper models without gate-equivalence, dropping gates/independent acceptance, merging tasks for startup savings, automatic command truncation, sub-leads.
