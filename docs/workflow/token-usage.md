# Token usage — lookup only

Cost = sum over calls of resident context (cache read ~62 %, cache write ~23 %, output ~15 %). Levers are fewer calls and a smaller resident context, not shorter prose. Sources: [prompt caching](https://code.claude.com/docs/en/prompt-caching), [costs](https://code.claude.com/docs/en/costs).

## Measure
- `scripts/dev/transcript-stats DIR_OR_FILES...`: one row per session (tier, cost, calls, first-call tokens, refusals, tool tokens) plus per-tier summary; one file prints the detailed flow. Pass `--price TIER=in,out,read,write` for tiers without a built-in price. Transcripts: `~/.claude/projects/<slug>/*.jsonl`.
- `scripts/dev/token-ledger ledger|summary|audit|replay|validate|guards FILES...`: content-free per-call ledger of Claude Code transcripts and Codex rollouts (`~/.codex/sessions/**/rollout-*.jsonl`); audit ranks sources in tokens and USD with a lever and its replayed saving; `replay --lever SPEC` prices a counterfactual on the recorded calls (specs and assumptions: `token-ledger --help`, `ops/ledger_replay.rs`); `guards` prints re-read, retry, refusal and first-merge gate rates to compare next to cost. Resumed sessions copy their parent's history: the ledger keeps copied rows once (`--raw` keeps them).
- Compare changes on pinned tasks and bases: cost per accepted task, calls, first-call tokens, refusals. `/usage` shows the cache hit line live.

## Keep the cached prefix stable
- Any change to tool definitions, system prompt or model recomputes the whole prefix. Batch `.claude/settings.json` and `AGENTS.md` edits into one commit; never switch model or fast mode mid-session. A bare tool deny removes its schema from the prompt (once per session start).
- CLAUDE.md/AGENTS.md edits apply only at session start, `/clear` or compact. Volatile state (handoff, notices) arrives as conversation messages, never in the prefix.
- Main conversation keeps the cache 1 h on a subscription; subagents and compaction only 5 min. A turn after a longer idle rewrites the whole context: archive and hand off a small brief instead of resuming an idle worker (lead.md degraded-worker rule).
- First-call context is ~12.9 K tokens in a nested probe (no cloud connectors; the cloud session adds connector instructions); re-measure with `transcript-stats` after any settings, skill or MCP change. Remote-tool schemas surface at call 2.

## Reduce calls and resident context
- Every tool result stays resident and is re-read on each later call: 1 KB costs ~430 tokens x remaining calls (tool results 2.0-3.0 bytes/token, fitted out of sample by `token-ledger validate`; prose ~3.7). Keep outputs ≤2 KB; bound logs to errors, metrics and paths.
- [hooks](hooks.md): `stilra-dev hook result-digest` (PostToolUse, `updatedMCPToolOutput`) replaces claude-code-remote `get_session`, `archive_session`, `list_sessions`, `list_events` (result pages), `create_session` and trigger results with a digest of the fields the lead acts on; the raw JSON is in `.target/lead/tool-results/`, path on the digest's last line. Other shapes pass through unchanged. Keep digest fields in step with lead.md before dropping any.
- One call per intent: `explore`, `read FILE:A-B FILE2:C-D`, `lead-event`, `merge`, `watch`. Search/read bursts were ~12 % of lead calls.
- Hook refusals cost a full-context turn: refusal text names the allowed command first and stays short. Heredoc file writes recur; use Write/Edit.
- Messages between sessions stay resident for the rest of the cycle: ≤600 B, content in the commit body. Each notification also carries ~3 KB of harness wrapper; `crossSessionInbound: hold` delays delivery until read. Lead 12-08..10: notification-started turns were 42 % of lead cost (478 turns, ~4.6 calls each, $0.28 per turn at 208K mean context); 342 of 471 came within 5 min of the previous one.
- Lead context occupancy is the largest term (mean 208K per call). Owner rule: no handoff, session rotation or compaction before the 300K window; cut what enters context instead (fewer turns, smaller results, smaller prefix).
- Compaction: window 300 K is owner-set and must not be lowered; no setting changes. Compact at task boundaries with instructions that keep decisions, branch/SHA and open asks (`stilra-dev hook compact-focus`).
- Delegate high-volume reads to a mid-tier (Sonnet/Sol/Flash) subagent only when the digest is far smaller than the reads (a 10-call read at 60 K context costs less than at 220 K); acceptance checks stay with the lead.
- Thinking is ~75 % of output and ~10 % of spend; keep effort at the default, no low-effort classes without a gate-equality A/B.

## Providers
- Claude Code (`.claude/settings.json`): `bashOutputMaxChars` 16000 persists larger Bash output to a file with a 2 KB preview; `includeGitInstructions: false` (repo commit rules apply); bare denies for unused deferred tools and `Agent(name)` denies for unused subagent types drop their prompt text. Never deny claude-code-remote tools named in lead.md, ReadNotifications, SendUserFile, AskUserQuestion, ToolSearch, Skill, ListSkills, TaskStop or `Agent(Explore|general-purpose|web-fetch)`. Re-measure with `claude -p --output-format stream-json --verbose --settings FILE` (init lists tools; first `usage` is the prefix).
- Codex (`.codex/config.toml`): `tool_output_token_limit` caps stored tool output (truncates, no file); `skills.bundled.enabled = false`. Keep `web_search` and `view_image` (research and UI work need them).
- Both: prefix caching is automatic; keep the prefix byte-stable (above).

## Not worth it
Output-compression proxies (cost -3 %..+48 % measured, arXiv 2607.12161); shorter briefs or reports; cheaper models for code without quality evidence; dropping gates or independent acceptance; merging tasks to save startup; auto-truncating commands via `updatedInput`; sub-leads; shrinking AGENTS.md/worker.md below the judgment and safety rules (every cut needs an intent map: past trims lost design rules).
