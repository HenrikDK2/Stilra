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
