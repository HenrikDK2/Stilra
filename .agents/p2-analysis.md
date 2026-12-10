# P2 analysis: token model of the agent workflow, lever plan, Phase 3 recipe (P25, 2026-12-10)

Working doc, deleted at Phase 2 end. Base a1f97bef. Numbers are measured unless marked **est**.
Sources: `.agents/p2-data/*` (get_session cost of 31 Phase 1 workers, 3 lead transcripts), six worker
"p2 stats" commit bodies (tips of origin/worker/{t2-boot-harness, phb-port-hdr-b, pha-port-hdr-a,
hc-harness-core, pnt-port-notifications, tc-test-control}), this session's transcript (7th sample).
Reproduce: `scripts/dev/token-proof.py sample git:origin/worker/phb-port-hdr-b ... ~/.claude/projects/*/*.jsonl`.

## 1. Prices (fitted, exact)
Least squares over get_session cost_usd of Phase 1 sessions: USD per M tokens in/out/cache-read/cache-write
- Opus 4 / 20 / 0.20 / 8: all 9 Opus sessions within 0.2 % (T2 1.3 %). Sonnet 2 / 10 / 0.10 / 4: 18 sessions, max residual $0.003.
- Haiku: 3 sessions fit no price vector (CI $0.54 for 8.4M reads); 0.5 % of spend, ignored.
- Ratio write/read = 40 on both tiers; Opus = exactly 2x Sonnet per token. So every break-even below holds for both tiers.

## 2. Model
For a session of N calls, call i reads its whole context C_i from cache, writes the new tokens, emits output:

    cost = r * sum(C_i) + w * W + o * O,   C_i ~ F + G*i (linear until compaction)  =>  sum(C_i) ~ N*F + G*N^2/2

F = first-call context (prefix), G = tokens added per call (tool results + own output + reminders + messages),
W = tokens written (~ every added token once, plus full rewrites after a >1 h gap or a compaction), O = output.
Consequences (both tiers, from the formula):
- Reads are quadratic in calls. 20 % fewer calls at equal G cut reads 33 % (PHB: 33.5M -> 22.5M tokens).
- A token added at call i is re-read N-i times: a 1 KB result (~270 tok) at mid-session of a 250-call
  Opus session costs 270 * (8 + 0.2*125) / 1e6 = $0.009, ten times its write.
- Marginal Opus call at 120K context: $0.024 read + its result/output downstream = $0.06 measured-average-equivalent (**est**).
- Fit check: N*mean reproduces cache_read of all samples (identity under linear growth); histograms are flat
  50K-200K, i.e. growth is roughly linear (no sample compacted more than once).

## 3. Measured sessions (7 samples + lead)
| tag | tier | kind | $ | calls | first | mean | peak | read M | write M | out K | G tok/call | refusals |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| T2 | opus | harness | 12.35 | 234 | 23K | 116K | 222K | 26.7 | 0.43 | 144 | 795 | 12 |
| PHB | opus | port | 11.75 | 284 | 23K | 118K | 223K | 33.2 | 0.34 | 117 | 669 | 4 |
| PHA | opus | port | 11.12 | 246 | 23K | 117K | 223K | 28.5 | 0.34 | 132 | 764 | 5 |
| HC | opus | harness | 10.59 | 226 | 23K | 121K | 224K | 27.0 | 0.42 | 128 | 867 | 6 |
| TC | opus | feature | 7.14 | 135 | 23K | 145K | 209K | 19.3 | 0.21 | 83 | 1807 | 8 |
| PNT | sonnet | port | 4.06 | 177 | 23K | 116K | 224K | 20.3 | 0.27 | 92 | 1051 | 9 |
| P25 | opus | analysis | 3.3* | 56* | 24K | 100K | - | 5.5 | 0.14 | 57 | - | 3 |
| lead | opus | lead 343 min | 25.93 | 441 | 40K | 159K | 258K | 69.2 | 0.80 | 285 | 540 | 8 |
*P25 snapshot mid-session. Other kinds, cost only (tsv): fix FL/FL2 sonnet $1.81/$1.94; research R0 $1.48;
merge/rebase RB-* sonnet $0.17-0.25; inventory CI haiku $0.54; audit BA $0.04.
Per tier (31 workers): Opus 9 $70.46 (median 7.40), Sonnet 19 $44.76 (1.81), Haiku 3 $0.59. Lead window ~18 % of fleet+lead.

### 3.1 Where the dollars go (six worker samples, $57.3 modelled vs $57.0 measured)
| term | $ | share | mechanism |
|---|---|---|---|
| tool results re-read | 16.0 | 28 % | Bash 33-57 % of reads per session; Read 22 % in HC (PNGs) |
| cache writes | 15.0 | 26 % | ~70 % of written tokens are tool results (**est** from growth shares); rewrites after >1 h gaps (T2, HC each 1 gap >3600 s) |
| output | 13.0 | 23 % | thinking 31-38 % of output; tool inputs 92-172 KB/session (Write content 45-100 KB), visible text 9-12 KB |
| prefix re-read | 5.7 | 10 % | F = 23K x N |
| own output re-read | 5.1 | 9 % | written code and commands stay resident |
| reminders re-read | 2.5 | 4 % | task_reminder 17-33/session (8-16 KB), silent_turn 23-36, edited_text_file 9-20 (4-17 KB) |
| messages/notifications | 0.5 | 1 % | 1-4 ReadNotifications, 3.9-14 KB, ~90 % harness envelope |
Tool results incl. their writes ~46 % of worker cost: the controllable term.

### 3.2 What the large tool results are (top-20 results of 5 sessions, 684 KB)
file reads 56 % (whole-file `cat`/read.py of 5-12 KB: PHA ~95 KB orienting, HC ~60 KB, TC ~60 KB, PNT ~80 KB),
images 19 % (HC: four PNG shots 131 KB), command output 15 %, docs and plans 9 %, notifications 1 %.
Bash result mean 1.1-1.7 KB/call. Builds/tests are bounded already; source orientation is not.

### 3.3 Calls by cause (worker self-reports, **est** calls of total)
| cause | T2 | PHB | PHA | HC | PNT | TC |
|---|---|---|---|---|---|---|
| brief gaps (sibling interface, env facts, base lint state, build cmd) | ~40 | ~63 | ~40 | ~30 | ~15 | ~18 |
| lint discovered late / rule-by-rule | ~25 | ~10 | 4 runs | 7 runs | ~6 | 3 runs |
| test-tool flag discovery (stress, durations, filters) | - | ~8 | ~15 runs | - | ~10 | ~3 |
| hook refusals + retry | 12 | 4 | 5 | 6 | 9 | 8 |
Mean ~35 brief-gap calls of 217 (16 %). Refusals 44 in 6 sessions: heredoc 20, sleep 6, output>8 KiB 6, multi-cat 4, commit-paths 4, other 4.

### 3.4 Lead (343 min transcript)
Reads: prefix 25 % (F 40K vs worker 23K), own output 23 % (briefs 120 KB, Write 96 KB), reminders 14 %
(queued_command 89 KB = messages arriving mid-turn), MCP results 12 % (list_sessions 5 calls 149 KB,
archive_session 23 x 3.5 KB echo = 82 KB), Bash 11 %, ReadNotifications 9 % (61 x 3.4 KB). $0.059/call.

## 4. Session length, splitting, idle (from the model, both tiers, w/r = 40)
- Split at a seam: two sessions of N/2 cost N*(F+D) + G*N^2/4 instead of N*F + G*N^2/2. PHB (284 calls, G 669,
  D = 3K delta brief): reads 33.5M -> 20.9M (-38 %), session -21 %. Re-exploration in the second half breaks
  even at ~12M tokens of extra reads (~150 extra calls): never reached by a one-deliverable seam.
- Fresh session vs continuing k follow-up calls at context C (delta brief D 3K, re-read E 30K, k = 30):
  warm cache: fresh is cheaper when C > F + D + E/2 + 40*(F+D+E)/k = ~115K;
  cache expired (>1 h idle): resume rewrites C at w, fresh is cheaper when C > ~50K, i.e. always in practice.
  A resume after 1 h at 150K costs $1.20 Opus / $0.60 Sonnet before any work.
- Package size: cost grows ~N^2; at G 750 a 150-call session reads 11.9M (Sonnet ~$2.5, Opus ~$5 all-in),
  a 280-call one 33M (Opus ~$11.7). Target <= 150 calls per session.

## 5. Tier and effort
- Phase 1 Opus tasks that match the Sonnet tier by area: PHB, PHA (journey case ports; Sonnet ported PNT/PFA/PFB/PPD
  at $4.06-8.97 with gates green), PI (port integrate), HF (HDR findings, research). Same calls at half price:
  -$14.8 = 12.8 % of the $115.8 worker fleet. Keep Opus: T2, HC, TC, IP (compositor test control, virtual clock,
  in-process fixture inside `wm`), NI (compositor panic fix). Risk: Sonnet quality on GPU-path faults (PHA's planted
  faults); proof: PHB rerun on Sonnet with equal gates.
- Effort: owner fixed medium everywhere; thinking is 31-38 % of output = ~7-8 % of cost. No lever under the constraint;
  "high pays" not testable without an A/B the owner has not asked for.

## 6. Levers, ranked by modelled saving (fleet = $115.8 Phase 1 workers; lead = $25.9 per 343 min)
| # | lever | mechanism | saving (model) | quality risk | owner | proof |
|---|---|---|---|---|---|---|
| 1 | Tier by area (lead.md WP 2.4) | Opus only compositor/low-level/security review; ports, harness glue, research Sonnet | -$14.8 (12.8 % fleet) | Sonnet misses GPU-path subtleties; gates catch | P25 (rule), lead | PHB on Sonnet, equal gates |
| 2 | Package <= 150 calls, split at seams, one deliverable | reads ~N^2 | -21 % per 280-call session; 6 sessions >200 calls: ~-$11 (10 % fleet) | more handoffs; delta brief must carry facts | P25 (rule), lead | pinned PHB as two packages vs one |
| 3 | Brief facts + context pack | env facts, sibling interfaces (branch/SHA/API), base lint state, build/test command, API outline instead of orientation reads | ~35 calls (16 %) + ~50 KB early reads per session: -12..15 % (**est**) | stale facts mislead; state SHA | lead habit; P25 brief rule; Phase 3 pack recipe §8 | calls before first edit, total calls on reruns |
| 4 | Read discipline | outline + ranges for files >3 KB; no PNG reads when the assertion text explains; one look, cropped | file reads 56 % + images 19 % of top results: -5..8 % (**est**), HC -9 % | missing context -> extra calls | worker.md (P22), hook nudge (P22) | largest results list; images bytes |
| 5 | Lint right after first compile; all rules in one run | T2/HC/PHA/PNT re-ran lint 3-7x and rebuilt after renames | -10..25 calls/session: -5 % (**est**) | none | P22 (verdict verb could include lint) | lint runs per session |
| 6 | Idle >1 h or context >115K with separable work: fresh session + delta brief | avoids C*w rewrite; §4 | $0.6-1.2 per resume; writes are 26 % of cost | delta brief loses detail | P25 (lead.md rule) | write/peak ratio of resumed sessions |
| 7 | Lead MCP results | watch.py/get_session instead of list_sessions (48 KB/call), one-line archive wrapper | -38K tok resident: ~-$2.6 per lead window (10 % lead) | none | P23 | lead result bytes per tool |
| 8 | Fewer cross-session messages | each costs ~3.4 KB envelope resident + one wake (~$0.07 Opus lead); 61 per window | halving: -$2 per window (8 % lead) | slower status | lead habit, P23 | ReadNotifications count/bytes |
| 9 | Refusals 7.3 -> <1 per session | each refused call re-reads ~120K | -2..3 % | none | P22 | refusals per session (token-proof) |
| 10 | Lead prefix 40K -> worker-like | SessionStart handoff + lead-only text re-read 441x | -17K x 441 x $0.2/M = -$1.5 per window (6 % lead) | lead loses handoff detail | P21 | first-call tokens of lead |
| 11 | Test-tool flags | `test-crates --stress N`, per-test ms (PNT, PHB, PHA wrote own loops) | ~10 calls per port task: -3 % on ports | none | unowned (iteration tooling): lead | calls on PNT rerun |
| 12 | Edit over whole-file Write | Write content 45-100 KB/session is output ($20/M Opus) and resident | -2..3 % | none | worker habit | tool-input bytes |
| 13 | Reminders | task_reminder 17-33/session: deny Task* tools for workers is not per-role; edited_text_file from scripted checkouts of read files | -1..2 % | lead uses TaskCreate | P21 | reminder bytes |
| 14 | Commit-body reports read bounded | lead reads `git log -1 --format=%B | head -15`; report puts verdict in first lines | lead Bash top results 7-18 KB each: -2 % lead | lead misses detail -> reads rest on doubt | P23 | lead Bash bytes |
Rejected (measured or constrained): compaction window changes (owner), effort changes (owner), output-compression
proxies (cost -3 %..+48 %, arXiv 2607.12161), shorter briefs/reports, lead sub-leads, subagent digests for lead
reads (lead read bursts are small greps, 1b.8b of the 12-09 plan), dropping gates or independent acceptance.
Sum of mid estimates, not additive (1-3 overlap): worker fleet -35..45 %, lead -25..30 %; WP 2.5 target -25 % reachable by 1+2+3 alone.

## 7. Implemented here
- `scripts/dev/token_model.py` (prices, jsonl parser, resident-term and activity decomposition, compaction reset),
  `scripts/dev/token-proof.py` (sample / tasks / prepare / compare; reads jsonl, stats text, `git:REF` commit bodies),
  `scripts/dev/test_token_proof.py` (8 tests, in `just test-lead-tools`).
- Pinned tasks (`token-proof.py tasks`): Opus PHB (port), TC (feature); Sonnet PNT (port), FL2 (fix); Haiku CI
  (inventory), BA (audit). `prepare TAG` = Phase 1 base + current workflow paths restored from main, so the rerun
  measures the workflow, not newer product code. `compare TAG=SPEC... --gate TAG=green` -> PASS at <= -25 % summed cost.
  Before-numbers are single Phase 1 runs (n=1, run-to-run noise unknown, **est** +-20 %): rerun the two Opus tasks
  twice at the untouched base as control (~$40) before reading a 25 % delta as real.
- lead.md WP 2.4 rules (tier by area, package size, fresh session break-even, brief research), net-zero bytes.
- `scripts/dev/context-pack.py PATH... [--symbol NAME]` (lever 3, Phase 3 recipe): line counts with limit flag, public API
  outline, `test-crates -p` crates, journey selection with case names, symbol callers; bounded to 6 KB.
  `scripts/dev/test_context_pack.py` (5 tests). Measured on the S6 "output scaling" leaf (7 files under
  `packages/wm/wm/src/output/`): pack 3.5 KB vs 41.7 KB of whole-file text (-92 %), one call instead of ~7.

## 8. Phase 3 recipe: refactor work package
Brief = assignment YAML plus a context pack (<= 6 KB, `scripts/dev/context-pack.py`, run by the lead once per package, pasted):
1. Owned files with line counts (<= 12 files changed; one extraction, move or rename family per package).
2. `just outline` of the moved/narrowed API (signatures only) and `explore.py SYMBOL` caller counts per file.
3. Mapped checks: crates for `test-crates -p`, journey cases from `journey-paths.toml`, lint rules that bind the path
   (crate graph layer, 500-line limit, unsafe confinement), known base lint state.
4. Conventions: link to the `architecture.md` section and the one-line reason; sibling packages in flight (branch, SHA, API names).
5. Environment facts: build command for the feature, sandbox limits, test filter syntax.
Loop: edit -> verdict verb (build + affected tests + mapped cases, five lines) -> fix; lint after the first compile;
push per milestone; commit-body report. Tier: Sonnet for mechanical slices (S6 preparation, S5, S7, S8, S11-S14);
Opus for S3, S4, S6 extractions, S10. Predicted per package (model, G 0.6-0.75K with pack): 120-150 calls, reads
9-12M: Sonnet ~$2-2.5, Opus ~$4-5; Phase 1-style 250-call packages would cost ~2.5x. Phase 3 **est**: ~40 Opus
packages x $5 + ~60 Sonnet x $2.5 = ~$350 workers + ~20 % lead.

## 9. What P20-P23 miss (from their pushed diffs at 07:20; P23 not pushed yet)
- P20 (token-usage.md, multi-session stats): no per-term or per-cause decomposition; says keep outputs <= 2 KB, but the
  large results are source orientation reads and images, not command output; no quadratic call model, split or fresh-session
  break-even numbers; no tier evidence; writes (26 %) treated as inherent though >1 h gaps rewrite whole contexts.
- P21 (prefix budget 4300 B worker chain): lead first call is 40K vs 23K for workers; reminders (4-14 %) recur every call
  and are not prefix.
- P22 (verdict verb, guard false positives): lint is the most repeated loop and should be part of the verdict; no guard for
  PNG Reads (19 % of top results); heredoc refusals still dominate (20 of 44): the refusal must name a working file-writing
  path the agent can use at once (Write to scratchpad, `python3 -I`); sleep refusals (6) need a `bg`/`retry` helper.
- P23 (lead bookkeeping, per brief): list_sessions 149 KB and archive echo 82 KB per window, unbounded report reads (7-18 KB),
  61 notifications per window with ~3 KB envelopes each.
- All: no proof harness for WP 2.5 before this (token-proof), and no Phase 3 package sizing from a cost model.
