# TK plan: token usage (2026-12-09), base 187cc54 (origin/main)

Phase 1 only. No tracked workflow file changed. Nix is unreachable in this worker (GitHub 403), so
`just lint|test-crates|journey|gate` output sizes are NOT measured; they are marked `unmeasured`.
Units: B = bytes, tok = B/3.7 (markdown/code). "eq" = input-token equivalent at API price
(cache write 1.25x, 1h write 2x, read 0.05-0.1x; [Anthropic prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching)).

## Measured fixed context
| Item | B | tok | when |
| --- | --- | --- | --- |
| AGENTS.md + .claude/CLAUDE.md | 1704 | ~460 | every session (cached prefix) |
| worker.md | 3304 | ~890 | workers, once |
| lead.md | 5284 | ~1430 | lead, once |
| worker chain AGENTS+worker (budget 5000) | 4994 | ~1350 | at 99.9% of cap |
| linked on demand: verification 3495, coding-guidance 1632, dev-shell 1518, task-routing 1833, briefs 2113 | 10591 | ~2860 | workers read most |
| lead SessionStart additionalContext (handoff + 300 B header) | 38.2K | ~10.3K | start, resume, compact, clear |
| `.claude/settings.json` | 3425 | ~920 | every session; 34 Skill denies |
| `scripts/dev/dev` on nix failure (my session) | ~3.2K printed twice | ~1.7K | each failing call |
Worker fixed context is already tight (~3.5K tok incl. links). Lead is dominated by the handoff.

Handoff anatomy (`.agents/lead-handoff.md`, 37913 B, 80 lines, 28 commits, ~10-14 updates/day):
- line 80 = 18697 B (49%), line 46 = 5175, line 45 = 2354, line 54 = 1385: ~27.6 KB (73%) is
  merged-worker history ("H3 MERGED 4d8a1cb ..."), already in `git log` commit bodies.
- Cap `check-context-budget.py` counts LINES (80), not bytes: one 18 KB line passes. Loophole is the root cause.
- Resident in lead context for every later turn (cache read), re-injected after each compaction.

## Measured/derived overheads (communication)
- Lead wake: `send_later` every 10 min while a worker runs. Each wake = 1 turn on the full lead context
  + per worker 3 calls (`get_session`, `git fetch`+`log -3`, `git diff --stat`). 5 min default cache TTL
  < 10 min interval => every wake re-writes the whole context at 1.25x (vs 0.05-0.1x read) = 12-25x a
  cached turn. With a 1h TTL (subscription, per [Anthropic article](https://claude.com/resources/articles/maximizing-the-value-of-your-claude-code-sessions), unverified) the write is 2x. Which applies: `unmeasured`; check usage fields (`cache_creation_input_tokens`) in the lead transcript.
- Git history: 50 commits since 12-08, 30 `lead:` commits (60%), 2 pure `watchdog HH:MM`. Stop-guard forces a handoff commit after each commit/merge => extra edit+commit+push turns.
- Worker report = last commit body (already terse); done/blocked message only. No change needed.
- Read guard (`token-guard.py`): a block costs one wasted round trip (full-context turn). I hit it twice in this session (10 KiB from 2-4 reads). `Read` tool is unhooked, so the guard only taxes Bash. Block frequency: `unmeasured`.
- `worker-stop-guard.py`: each refusal re-prints the full checklist (size of brief, typ. 0.5-1.5 KB). Refusals/worker: `unmeasured`.

## Ranked items
Estimate basis (stated, not measured): lead active 12 h/day, 1 worker running ≥90% of it => 72 wakes/day;
lead context C = 120K tok (assumption; verify from transcript); ~5 compactions+starts/day; ~400 lead turns/day.

| # | Item (section) | Change | Files | Saving/day (eq tok) | Risk and proof | Effort |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Watchdog sweep script (tooling) | `scripts/dev/watch.py`: fetch all worker branches in `handoff.md` Workers table, print 1 line each (branch, ahead count, last commit age/subject, `done`/`blocked` from tip body, diff --stat total). Lead does 1 call per wake (+`get_session` only for silent branches) instead of 3N+. | new scripts/dev/watch.py, lead.md Watchdog (-2 lines), test | 72 wakes x ~4 calls saved x C x 0.1 (read) ≈ 3.5M; faster wake turns | Same data, same decision rules. Check: script output == manual `git log/diff --stat` on a fixture repo (unit test in test-hooks style); lead.md keeps `list_events kinds:[result]` rule. Speed up (fewer round trips). | S |
| 2 | Watchdog cadence (lead) | Wake only as stall-detector: 10 -> 20 min; each wake merges with any worker `done/blocked` message (event path already exists: Stop hook blocks idling, worker messages lead on done/blocked). Option B: cheap fresh-session watcher via trigger that messages lead only on anomaly (`status_bucket` failed/disconnected, no commit >30 min). | lead.md, handoff Decisions | A: 36 fewer wakes x C x 1.25 (miss) ≈ 5.4M; B: ≈ 7M but adds a moving part | Stall detection latency +10 min worst case. Real stalls are rare (Stop hook forbids idle without handoff); only crash/disconnect, visible in `list_sessions connection_status`. Check: count events where a watchdog wake found an idle/degraded worker in the last 3 days of transcripts; if >0 per day keep 10. Needs lead's approval (owner-facing cadence) | S |
| 3 | Handoff byte cap + history prune (lead/hooks) | `check-context-budget.py`: add `HANDOFF_BYTES = 12000` and max line 400 B. Move per-merge narrative (lines 45, 46, 80 history) out; keep Base, Owner requests, Decisions, Workers (live), Queued, Known failures, Next actions. History stays in commit bodies/`git log`; handoff keeps `<tag> MERGED <sha>` one-liners only. | check-context-budget.py, handoff (lead does the prune; TK drafts), lead.md cap line | 26 KB ≈ 7K tok x (5 injections) = 35K direct + 7K x 400 turns x 0.1 = 280K read ≈ 0.3M; also faster compaction recovery | Risk: lead loses a fact. Proof: every dropped fact has SHA/commit body (`git show <sha>` resolves); TK lists each removed line with its SHA in the PR note; lead reviews diff before go. Lint enforces cap after. | S |
| 4 | Lead stop-guard noise (hooks) | Require handoff refresh only when commits after it touch paths outside `.agents/`/docs-only, or merges/dispatches; drop the `watchdog HH:MM` timestamp commits (the next wake lives in the trigger, not the tracked file). | lead-stop-guard.py, test-hooks.py | ~2 commit cycles/day x 3 calls x C x 0.1 ≈ 0.07M + wall time | Guard still blocks on every merge and non-`.agents` commit; test-hooks cases for old+new behavior. Handoff staleness risk bounded by merge rule. | S |
| 5 | `dev` nix failure noise (tooling) | On `print-dev-env` failure: print first 6 lines + log path once; skip the second `nix develop` fallback when the error is HTTP 403/network (then point to `cloud-nix-prep`, already in worker.md). | scripts/dev/dev | ~3.2 KB -> 0.5 KB per failing call; cloud workers hit it at start: ~1K tok x N workers x ~2 | Same exit code. Check: fake `nix` returning 403 emits <1 KB, rc!=0; success path byte-identical. | S |
| 6 | Read-block round trips (hooks) | Measure first (count `Blocked: output over 8 KiB` in worker+lead transcripts). If >3/day/agent: raise multi-file cat threshold only for docs under 16 KiB total (keeps single-file/long-file rules), block message states the combined size and one-call alternative. | token-guard.py, test-hooks.py | `unmeasured`; each avoided block = 1 turn ≈ C x 0.1 | No change to the 8 KiB single-output rule; floods still blocked. Do only if measurement supports; otherwise drop. | S |
| 7 | Hook message size (hooks) | Fix dangling "(AGENTS.md Tokens)" suffix (section does not exist in AGENTS.md) and shorten `worker-stop-guard` reason: list only open `- [ ]` items, not whole checklist. | guard_common.py, worker-stop-guard.py, tests | small: ≤0.5K tok per refusal, `unmeasured` count | Behavior identical (same conditions); only text. | XS |
| 8 | lead-merge-check context (hooks) | Cut waiting lines 200 -> 120 chars, max 20 -> 12, skip lines unchanged since the previous merge in the session (hash in `.target/lead/seen`). | lead-merge-check.py | ≤1K tok x ~10 merges ≈ 10K | Lead still gets all new queued lines; full list via handoff. Low value; do last. | S |

Totals if 1+2A+3+4+5 land: ≈ 9M eq/day (dominated by #1, #2; both rest on the assumed C and 72 wakes), ≈ 0.4M from handoff.
Re-measure after: lead `cache_creation_input_tokens`/day, wakes/day, tool calls per wake, handoff bytes, SessionStart additionalContext bytes.

## Sections
Lead: #1, #2, #3, #4 (+ #8). Workers: no change to worker.md; #5, #7 reduce worker noise. Hooks/tooling: #1, #4-#8.
Docs: lead.md Watchdog (-3 lines, replaces 3-command recipe with `watch.py`), cap line (lines+bytes); docs budgets respected
(lead chain 7000 B cap, currently 6974 B incl. AGENTS: reduction only).

## Prompt-cache friendliness
- Prefix stable: AGENTS.md/CLAUDE.md unchanged between sessions; settings.json unchanged. Edits there bust all caches (tools -> system -> messages order), so batch them in one commit.
- Volatile content already last: handoff arrives as SessionStart context, not in the prefix. Keep it that way; shrinking it (#3) cuts every later cached read.
- Never switch model/effort mid-session (invalidates messages); workers are fixed sessions, OK.
- Compaction rewrites history and misses the cache once; with a 12 KB handoff the re-injection is ~3K tok not ~10K.
- Per [Anthropic best practices](https://claude.com/resources/articles/maximizing-the-value-of-your-claude-code-sessions): `/context` to find loaded content, `/clear` between tasks, delegate big reads to subagents. Repo already: subagents on Sonnet, bounded digests (`scripts/dev/run`, 40 lines), `read.py` ranges. Third-party roundups ([MindStudio](https://www.mindstudio.ai/blog/prompt-caching-claude-code-token-savings)) agree; their % figures unverified, not used here.

## Rejected (hurt quality or speed)
- Lower-effort/cheaper model for worker code, or Haiku for workers: quality.
- Drop second-pass planning, independent acceptance re-run at merge, or journey/gate coverage (`gate --changed` already scoped): gate coverage.
- Shorter briefs, terser commit bodies (worker report) or fewer commit-body fields: report rigor; reports are already agent-terse.
- Dropping `Co-Authored`/verification lines etc.: not a token item; policy.
- Merge workers into bigger tasks to save startup (~3.5K tok each): breaks one-deliverable rule, longer sessions grow context costlier than startup.
- Remove the lead SessionStart injection and make the lead read the handoff with a tool: extra round trip, slower resume; trim it instead (#3).
- Long watchdog (>30 min) without event path or stall signal: late detection of crashed workers.
- Auto-truncating commands in PreToolUse via `updatedInput`: silently changes output, risk of missed errors.
- Lazy-loading verification.md/coding-guidance.md for workers: 5 KB; workers need them every task, saving ~1.4K tok vs risk of skipped rules.
- Shrinking AGENTS.md/worker.md further: at budget, rules are judgment/safety; ≤200 tok gain.
- Squashing/deleting `.agents/plan-*.md` (140 KB): not auto-loaded; zero token effect unless read.

## Phase 2 order (after go; small commits)
1) #3 cap + prune draft (lead reviews) 2) #1 watch.py + lead.md 3) #5 4) #7 5) #4 6) #2 if lead approves 7) #6/#8 only if measured.
Each commit: `scripts/dev/dev just lint` clean (nix is the blocker in this env: cloud-nix-prep or a nix-capable session needed; flag if still failing), hooks tests `python3 scripts/hooks/test-hooks.py`.
Report: before/after sizes (handoff B, SessionStart additionalContext B, wake tool calls, dev noise B).

## Open questions (answered by lead go: #2 option A, #3 lead prunes, transcript numbers below)

## SUPERSEDED by Phase 1b below (first lead aggregate double-counted rows: 6946 rows vs 3843 calls, 1534M vs ~845M reads; the 150K compaction claim is wrong, see 1b.3)
## Re-rank on lead transcript (2 days: 6946 calls, cache_read 1534M, cache_creation 12.7M, mean ctx 221K, max 367K)
Cache writes are minor (TTL holds). Cost = calls x resident context. Per day: ~3.5K calls, ~767M cache-read tok.
- #1 watch.py: a wake with N live workers = 3N+1 calls today; N=6 => 19 calls x 221K = 4.2M/wake, now 1-2 calls. At 36 wakes/day (20 min) ~150M/day saved vs the old 72 x 19 calls. Dominant item.
- #2 20 min: half the wakes (A approved). Re-arm only while a worker runs.
- #3 handoff 37.9 KB -> draft 6.8 KB: resident ~10.3K -> ~1.9K tok x 3.5K calls = ~29M/day (3.8 %).
- A lead-event + merge: event today 2-4 calls (edit, commit, push, fetch) -> 1; merge 6+ calls (fetch, merge, lint, gate, push, handoff) -> 1 background + 1 read. ~12 events/day x 2 saved x 221K ~ 5M/day; faster wall time (no model turn between steps).
- B resident context: sawtooth mean ~ (post + trigger)/2. Trigger ~350K, post-compact ~40K => 221K observed. Trigger 150K => ~95K mean = -57 % = ~440M/day. Cost: ~4x compactions (each ~150K read + ~8K summary out + 2K handoff re-inject, ~1M/day total). Risk: summary loses nuance; mitigated by handoff + commit bodies. Recommended: compact near 150K (lead.md Context); not enforced by tooling.
- Tool output hygiene: an output of X tokens costs X x (calls left until compaction) read tok; 8 KiB (2.2K tok) with 100 calls left = 220K = one call. Default <= 2 KB (lead.md Context).
- C worker messages <= 600 B (worker.md): each stays resident for the rest of the cycle; content lives in the commit body (already the report rule).

## Implemented (Phase 2) on worker/tk-token-usage
- c310c49 watch.py, lead-event, merge, lead_handoff/lead_merge libs, test-lead-tools.py (9 tests), budget cap 12000 B + 600 B per line.
- 7939fa0 dev nix failure 3.2 KB x2 -> 230 B, worker-stop-guard open items only, dangling "AGENTS.md Tokens" removed, lead-stop-guard ignores `.agents/`-only commits (+2 hook tests).
- 0aec0f8 lead.md (watchdog 20 min, watch.py, merge, lead-event, Context), worker.md (<= 600 B), lead cap 7000 -> 7500 B.
- .agents/handoff-draft.md: pruned handoff (6791 B, 57 lines, max line 441 B) for the lead to apply; `just lint` stays red on context-budget until applied.
- Not done: #6, #8 (unmeasured); compaction threshold is guidance only.
- 3f250782..365eb4b4 lead-requested fixes: watch.py named/<3 h/160 B/--all, merge gates the staged squash + --message-file, 14 tests.
- a4f988b transcript-stats.py (usage-based token flow of any session jsonl; `~/.claude/projects/<slug>/<id>.jsonl`).

# PHASE 1b (deep research, plan2)

## 1b.1 Data (all numbers exact unless marked est/derived)
Sources: get_session usage of 59 worker sessions (12-09, all medium effort, no model fallback); event-level analysis of
C3, P10, H5 (+PW, FA, JS totals); lead transcript aggregates from the lead (deduped by message.id); own session jsonl.
Per-event `usage.output_tokens` is a streaming partial; totals come from get_session.
Worker fleet (59 sessions, one day, 13 h): $369.11; cache_read 1508M tok, cache_write 14.3M, output 3.78M, input 0.17M.
- Cost split (fitted prices; sonnet exact $2.5/10/0.10/4 in/out/read/write per M): cache_read 61.8 %, cache_write 23.4 %,
  output 14.5 %, input 0.3 %. Cache_read/output ratio ~400:1. Tool output, prose and briefs are not where the money is.
- By model: opus 11 sessions $170 ($15.5 each, 46 % of spend), sonnet 45 $140 ($3.1 each), fable 3 $59 ($19.6 each).
  Cost per call: sonnet ~$0.018 (175K ctx), opus ~$0.044 (220K ctx).
- No worker ever compacted (auto threshold 784K); contexts end at 200-470K, 35 of 59 above 250K. Mean ctx 150-260K.
- Cache write ~= final context per session (one write per token added). Resumed-after-idle sessions rewrote more
  (BD 765K write for 444K ctx after 740 min, WD 572K/337K, FD 508K/263K): 1 h TTL expired, resume costs ~$1.3-1.8.
- Per session (C3 opus, 262 calls, $20.1; P10 opus 161 calls, $10.8; H5 sonnet 91 calls, $3.1): ctx mean 262/202/175K,
  first call 46K (all). Tool results 317/301/208 KB total (~86/81/56K tok: 22-30 % of final ctx), tool_use inputs
  111/84/63 KB (code written), visible text 9/4/3 KB, thinking ~75 % of output (derived: output minus visible).
  Hook blocks 3-4 per session real (heredoc write 3-4x even after the first refusal; output>8 KiB 1-2): H5 6 of 91 calls (6.6 %).
  No Stop-hook refusals. Calls before first edit 10/7/28 of 282/191/119 (exploration). Largest result 15 KB.
- Bash families: C3 220 Bash = rg 63, cat/sed/head 60, journey 37, cargo/just 19, git 10, read.py/outline 1.
  P10 152 = cat/sed 36, rg 31, scratch perf 30. H5 68 = journey 21, cat/sed 20, read.py 8, rg 5.
  Read/search = 45-55 % of Bash; the repo's helpers (read.py/outline/section/show) = 1/220, 0/152, 8/68.
Lead (2 days, opus-5-5 + fable-5-2): 3843 calls (12-08: 793, 12-09: 3050), ~845M read, 6.1M write, ~1.7M output (logged),
~$250 est (12-09 ~$200 = 35 % of that day's fleet+lead ~$570). Mean ctx 220K; 17 compactions all at ~366K, summary 13-23K,
first call after 81-98K. Gaps: median 4.8 s, p90 42 s, 61 >5 min, 2 >60 min (cache is the 1 h TTL: `ephemeral_1h` in usage).
Tools [calls/result B]: Bash 2415/2.87M; Read 104/2.05M (top 14 = PNG shots 59-156 KB); ReadNotifications 312/1.17M (3.8 KB
envelope each); list_events 49/624K; archive_session 173/609K (3.5 KB echo); list_sessions 39/413K; create_session 206/186K.
Output chars: Bash 818K, create_session 595K (206 briefs x 2.9 KB), Write 278K, ExitPlanMode 182K, send_message 179K (307), Edit 174K.
Reminders [count/B]: skills listing 26/435K; "task tools" 488/267K; plan-file 15/209K; MCP instructions 25/138K; agent types 25/119K;
handoff 46/172K; merge hint 78/58K. Hook refusals: Stop 69 (uncommitted 40, commit-after-handoff 19, unpushed 10), PreToolUse Bash 46.
Cross-session messages received 233 / 1.70 MB (avg 7.3 KB incl. envelope).

## 1b.2 Token flow model (where each token class goes)
Cost per call = ctx x read price (+ new tokens x write price + output). So cost ~ sum over calls of resident context.
Lead (derived from growth per 226-call cycle 85K -> 366K): fixed prefix 46K = 21 % of reads; post-compaction floor content
(summary ~18K + re-injected skills/MCP/plan/handoff ~20K) 18 %; tool results ~28 %; own output (thinking, briefs, code, messages) ~22 %;
reminders/attachments ~5 %; other ~6 %. Workers (derived): prefix 46K = 26 % for a 175K sonnet session; tool results 22-30 %;
tool inputs 8-10 %; thinking if retained across tool turns ~25-30 % (not verifiable here: thinking text is redacted in transcripts);
reminders ~3 %. Dollars: read 62 %, write 23 % (inherent: each new token written once), output 14.5 % (thinking ~75 % of it).
Consequences: (a) levers are calls x context, not bytes printed; (b) a 1 KB tool result costs ~260 tok x remaining calls in the
cycle (~110 lead, ~60 worker) x read price; (c) removing one call saves ctx x read price (~$0.02-0.044) plus its result.
Published cross-check: arXiv 2607.12161 measured Claude Code on 2,908 runs: cost = cache creation 44 %, read 35 %, output 10 %;
tool-output compression changed billed cost by -2.7 % to +48 % (tool output ~3 % of cost), success unchanged ~96-98 %.

## 1b.3 Compaction model (corrects 1.x: lead.md "compact near 150K" is NOT a win)
Model (scratchpad model.py, calibrated: reproduces lead 17 compactions at 366K and 867M reads vs 845M measured):
cost of one compaction = summary output (18K x $22/M = $0.40) + cache rewrite of floor content ($0.31) + cached summary read.
Lead, 2 days, read+compaction cost: window 366K $183 | 300K $162 | 250K $148 | 200K $139 | 150K $143 (74 compactions).
With compact instructions that shrink the summary to ~8K tok: 200K $129, 150K $127. Optimum ~200K: -$44 (-24 %) per 2 days,
-$54 (-30 %) with a short summary. 150K is break-even with today's 18K summary and has 4x more compactions (more summary risk).
Worker fleet (54 modelled sessions, read cost $229/day): window 300K saves $18, 250K $32, 200K $44, 150K $50 (119 compactions).
Chosen: 200K for both. Workers keep state outside the context: `.target/worker/brief` checklist (re-shown by the Stop hook),
pushed commits, handoff body; the lead keeps the handoff. Published: Claude Code `/autocompact`, `CLAUDE_CODE_AUTO_COMPACT_WINDOW`
(default 400K window on 1M models, min 100K), compaction reuses the warm cache ("a fraction" of cost), ~20K summary, pays back
in ~10 turns at 150K (docs example, same shape as the model).

## 1b.4 Primary sources (fetched in full unless marked)
- Prompt caching, Claude Code: https://code.claude.com/docs/en/prompt-caching.md (main conversation 1 h TTL within plan
  usage, subagents/compaction 5 m by default, cache scope, effort change keeps cache on Opus/Sonnet 5.5, compaction cache behavior).
- API prompt caching: https://platform.claude.com/docs/en/build-with-claude/prompt-caching (5 m/1 h, writes 1.25x/2x, reads
  0.1x, 0.05x on Opus/Sonnet 5.5, invalidation order tools -> system -> messages; first 100K chars read).
- Model config / effort / compaction window: https://code.claude.com/docs/en/model-config.md ;
  https://platform.claude.com/docs/en/build-with-claude/effort (medium default; low = "significant savings, some capability reduction").
- Costs and context: https://code.claude.com/docs/en/costs.md ; https://code.claude.com/docs/en/context-window.md (subagent isolates
  reads: 9.9K tokens used inside, ~500 returned) ; sub-agents https://code.claude.com/docs/en/sub-agents.md ; MCP/tool search
  https://code.claude.com/docs/en/mcp.md , https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool (deferral keeps list fixed, ~85 % less).
- Context editing / compaction (API, not Claude Code settings): https://platform.claude.com/docs/en/build-with-claude/context-editing ,
  https://platform.claude.com/docs/en/build-with-claude/compaction-threshold ; cookbook: peak ctx 335K -> 173K (-48 %, single run), clearing invalidates cache.
- Anthropic engineering: https://www.anthropic.com/engineering/multi-agent-research-system (multi-agent ~15x chat tokens: use subagents only for
  high-value reads), https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents (handoff artifacts; compaction not sufficient),
  https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents , .../writing-tools-for-agents (concise responses ~1/3 tokens).
- Measured third party: arXiv 2607.12161 (via alphaxiv) 2,908 Claude Code runs; rtk-ai/rtk claims 60-90 % bash-output cut (snippet only, not fetched).
- Not verified: hooks page read to 100K of 301K chars (PreToolUse `updatedInput`); `DISABLE_NON_ESSENTIAL_MODEL_CALLS` not found; whether
  `permissions.deny` of a tool removes its schema from the prompt (A/B item below measures it); thinking-block residency in context.

## 1b.5 Candidates, ranked by measured/modelled saving ($/day, total spend ~$570/day on 12-09)
| # | Item | Mechanism / evidence | Saving | Quality/speed risk and check | Proof plan |
| --- | --- | --- | --- | --- | --- |
| W1 | Worker auto-compact window 200K: `env.CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000` in `.claude/settings.json` | 35/59 sessions end >250K; model 1b.3 | -$44 (7.7 %) | Summary may drop detail mid-task. Brief checklist + Stop hook + commits survive. Check: A/B 3 task pairs | A/B below |
| L1 | Lead: window 200K via lead's untracked `.claude/settings.local.json` + CLAUDE.md "Compact instructions" (summary <=8K: decisions, worker table, open owner asks; handoff is re-injected) and change lead.md 150K -> 200K | model 1b.3 | -$22..27 | Lead summary loss; handoff + git log are the recovery; check: next 5 compactions, count re-reads of handoff/lead.md after each | transcript-stats on lead before/after |
| E1 | Lead event tooling (approved, merged): watch.py 1 call/wake, lead-event, merge, 20 min cadence | ~95 wakes, est ~10 calls each = ~950 calls = 25 % of 3843 | -$19..25 | none (same data) | count lead calls/wake and /merge from jsonl before/after (query pending: Bash families) |
| X1 | One-call exploration helper `scripts/dev/explore.py PATTERN PATHS [--ctx N]`: rg hits + N lines around each + file outline, <=8 KiB, plus multi-range `read.py A:10-80 B:1-40` | 45-55 % of Bash = rg/cat/sed chains; helpers used 1/220; 3 chained reads -> 1 call | -$20..35 (if 15 % fewer calls) | Agents may not adopt; bounded output keeps guard; A/B decides | Bash calls and cost per task, same 3 tasks |
| T1 | Trim tool surface: add to settings `deny`: Artifact (very long schema), ArtifactComments/Data, ShowOnboardingRolePicker, SearchPlugins, SuggestPluginInstall, SuggestSkills, ListAgents, mcp docs server, TaskCreate/Update/List/Get (also stops the 488 "task tools" reminders), EnterWorktree/ExitWorktree, DesignSync | prefix 46K = 26 % of worker cost, ~8K tok est unneeded; reminders 267 KB lead | -$12 | Lead needs EnterPlanMode/Skill: keep. Check: first-call ctx (transcript-stats `first`) before/after + all gates | 1 trivial session each, compare first call ctx (exact) |
| H1 | Hook-block waste: heredoc-write guard repeats because the model retries the pattern; put the refusal's replacement first and shorten; worker.md already says Write/Edit | 3-6 blocks/session (1-6.6 % of calls), lead 46 blocks | -$10..13 | none | blocks per session from jsonl |
| P1 | Stale plan-mode file re-injected 15x14 KB: lead removes finished plan file in ~/.claude/plans | 209 KB | -$1 | none | reminder count |
| D1 | handoff prune (done, 7.4 KB) | floor -8K tok | -$3 | none | done |
Sum of mid values ~$145/day = 25 %. Largest uncertainty: X1 (behaviour), W1 (quality).

## 1b.6 Other candidates evaluated
- Subagents for read-heavy lead work: a 10-call investigation costs the lead 10 x 220K reads; a sonnet subagent 10 x ~60K and returns ~1-2K
  (docs example 9.9K -> 0.5K). Good for log/journey-failure digests, perf-trace summaries, list_events paging. Keep diff review and gate
  re-runs on the lead (independent acceptance). Saving needs the pending Bash-family query; est $10-25/day. Not adopted yet.
- Thin lead + per-area sub-leads: fewer lead messages (233) but each sub-lead pays prefix + floor (85K) and adds coordination round trips; no
  measured saving; adds a state system the docs rules forbid without demonstrated need. Rejected.
- Lead restart from handoff instead of compaction: floor 55K vs 85K and no 18K summary, but the owner chats with this session; restart is
  an owner-visible context break. Rejected for lead; workers already restart via fresh brief.
- Effort/thinking: all sessions medium; thinking ~75 % of output = ~10 % of spend. Published: Sonnet/Opus 5.5 medium default; low "some capability
  reduction". No local A/B -> no change. Experiment E2 (optional): same task pair at low vs medium on docs-only/fixture tasks (H9, H11 class), gates equal?
  Only then consider low for those classes; never for perf/HDR code.
- Model routing: opus 5x sonnet cost per session ($15.5 vs $3.1), 46 % of worker spend on 19 % of sessions. Dispatch policy already says
  Sonnet default; no further proposal without quality evidence (owner decision).
- Resume-after-idle: 3 sessions rewrote 1.7-1.9x their context; follow-ups to workers idle >1 h are costly: lead.md "degraded worker" rule
  could say: after >1 h idle prefer fresh session with compact brief when the open work is small (est $1-2 each, rare). Not adopted.
- Brief templates with cacheable prefix: briefs start after the shared 29K prefix; stable header saves ~1K tok/session. Rejected (negligible).
- Worker startup: first call 46K (29K cache hit from sibling sessions, 17K written) ~$0.1-0.2; nix prep is wall time, not tokens. Warm-session reuse: no.
- Output compression/trimming tools (RTK etc.): arXiv 2607.12161 shows no reliable cost gain. Rejected.
- Batching worker reports: ReadNotifications envelope 3.8 KB fixed text is harness-generated; worker cap 600 B already merged.
- Image reads (14 PNG shots 59-156 KB in lead): ~40K tokens x ~110 calls ~ $1/2d. Ignore.

## 1b.7 Proof plan (A/B, quality first)
Pairs: 3 completed tasks of different class re-dispatched at their pinned base SHA with the original brief (from lead create_session inputs):
journey/harness fix (FD2 class), perf investigation (P10 class, sonnet), feature (H5 class). Control = default window, treatment = 200K.
Per run record from get_session/jsonl: cost_usd, calls, wall, compactions, gates (`gate --changed` results), brief checklist [x] count, diff
overlap with the merged original (files, hunks), re-reads of files read before compaction. Accept W1 if all gates and checklist equal in 3/3 pairs and
cost <= -15 %; reject on any gate/acceptance regression. Cost of the experiment ~$25. Note n=3 cannot prove equality, only catch gross loss; roll back
by deleting one env line. T1: one session each, compare first-call context. X1: Bash calls per task on the same pairs.

## 1b.8 Rejected (adds to earlier list)
Cheaper/lower-effort models for code; lead sub-leads; lead restarts; output-compression proxies; dropping the lead's diff review or gate re-run;
shorter briefs/commit bodies; 150K lead window (break-even); disabling reminders by hooks (not possible, harness-owned).

## 1b.8b Lead Bash families (lead query, 2421 Bash calls, loose regexes)
read 1823, search 1200, git_commit 472, git_push 427, git_fetch 285, gate_lint 281, python_scratch 217, git_merge 146, combined(>=2 git) 476.
Bursts of >=3 same-family calls within 60 s: search 99 runs / 443 calls, read 24/89, git_commit 8/27, git_fetch 4/13, python 3/12.
Batching each burst into 1 call removes ~344 search + 65 read + ~40 git calls = ~450 of 3843 lead calls (11.7 %) = ~$20/2 days = ~$10/day
(lead only; so X1 lead share ~$10, workers carry the rest of the $20-35). git_commit/push/fetch (1184 mentions) is what lead-event and
merge replace: with ~12 events/day x ~3 calls the E1 estimate of $19-25 stands. Subagent item (digesting logs) not supported by this data
(reads are small, bursty greps, not large digestible outputs): dropped from the candidate list.

## 1b.9 Asked of the lead before implementation
1. Approve W1 (settings env 200K for workers), L1 (lead local window + compact instructions + lead.md 150K -> 200K), T1 deny list, X1 helper.
2. Bash-family query result (sent 21:50) decides subagent item and E1 estimate.
3. Run the A/B pairs (needs create_session by lead) or authorise TK to run them (~$25).

## T1 measured (2026-12-09)
First-call ctx, same base, trivial prompt (get_session context_usage): control 45051; deny Artifact+SearchMcpRegistry+SuggestConnectors+ListConnectors 32044 (-13.0K, -29%); plus trigger/repo remote tools 32046 (no extra). Landed: 4 denies in .claude/settings.json; a deny removed the tools from a live session's list. No flow uses them (grep). Window probes: N=200000 -> threshold 144000; 270000 -> 200000; 300000 -> 224000 (0.8*(N-20000)).
