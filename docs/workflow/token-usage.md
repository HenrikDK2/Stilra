# Token usage — lookup only

Minimize repeated context and calls, not necessary evidence. Keep prefix stable; use [task routing](task-routing.md#context-budget) and [maintenance](docs-maintenance.md#read-and-write-budgets). References: [prompt caching](https://code.claude.com/docs/en/prompt-caching), [costs](https://code.claude.com/docs/en/costs), [context-file evaluation](https://arxiv.org/abs/2602.11988).

## Measure
- `scripts/dev/transcript-stats DIR_OR_FILES...`: tier, cost, calls, first-call tokens, refusals, tool tokens; one file gives detailed flow. `--price TIER=in,out,read,write` for unknown prices. Claude: `~/.claude/projects/<slug>/*.jsonl`.
- `scripts/dev/token-ledger ledger|summary|audit|replay|validate|guards FILES...`: content-free ledger of Claude and Codex (`~/.codex/sessions/**/rollout-*.jsonl`). Audit ranks sources/savings; replay `--lever SPEC` estimates counterfactual cost; guards reports re-read, retry, refusal and first-merge rates. Copied resume history deduplicated unless `--raw`.
- Use paired accepted-task trials per maintenance; never treat fewer tokens or a replay as proof of equal implementation quality.

## Keep the cached prefix stable
- Tool definitions, model and system prompt changes invalidate the prefix; batch settings/instruction edits. Never switch model or fast mode mid-session. Volatile state goes in messages; AGENTS.md changes load on session start/reset/compact.
- Re-measure first-call context after settings, skills or MCP changes. Cache lifetimes depend on provider/session; archive only per lead rules, never solely to cut the owner-set 300K window.

## Reduce calls and resident context
- Batch `explore`/`read FILE:A-B FILE2:C-D`; use retained manifests only while exact bodies remain available. Target ≤2 KB per result; raw logs local, return errors, metrics and paths. Never truncate required contracts or failure evidence.
- [Result digest hook](hooks.md) keeps lead-relevant fields; raw remote results in `.target/lead/tool-results/`. Keep fields in step with lead decisions. Bound refusals; use Write/Edit, not heredoc. Worker messages ≤600 B; status via trailers; `crossSessionInbound: hold` delays delivery until read.
- No early handoff/rotation/compaction or lower model effort. Compact at task boundaries only under owner policy; preserve decisions, SHA and open asks. Delegate large lookup only when authorized and cheaper; acceptance stays with lead.

## Providers
- Claude: `.claude/settings.json` uses `bashOutputMaxChars` (16K, persists larger output), `includeGitInstructions: false`; bare tool/Agent denies can remove schema. Never deny remote tools in lead.md, ReadNotifications, SendUserFile, AskUserQuestion, ToolSearch, Skill, ListSkills, TaskStop or Agent(Explore|general-purpose|web-fetch). Probe `claude -p --output-format stream-json --verbose --settings FILE`.
- Codex: `.codex/config.toml` `tool_output_token_limit` truncates without a file; keep web_search/view_image, bundled skills disabled. Do not lower existing limits without evidence.

## Not worth it
Compression proxies without measured wins, smaller briefs that lose intent, cheaper models without gate-equivalence, dropping gates/independent acceptance, merging tasks solely to save startup, automatic command truncation, sub-leads.
