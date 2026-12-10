# Phase 1 session baseline (children of lead, created >= 2026-12-10T02:00Z)

38 sessions in window (all 38 get_session'd). 7 still running at snapshot have no usage (CD, TD, TC3, TB, TA, GB, PWM). Minutes = updated_at - created_at (wall span incl. idle, not active time). Stats exclude blank-usage sessions. Raw: phase1-sessions.tsv.
Data quirks: SEL cost 2.55 USD in 2.5 min wall (87k output) looks inconsistent with span, likely long-running before archive; R0 input_tokens 474765 (uncached input, anomalous vs others ~100-5000); RB-FC2/SEL used_context 0 (no context_usage).

## Per tier

| tier | n | n_blank | total cost | median cost | total output | median output | total cache_read | median cache_read | total cache_write | median cache_write | median min | cw/cr |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | 9 | 4 | 70.46 | 7.40 | 832611 | 86669 | 175225321 | 19119400 | 2358366 | 242833 | 44.4 | 0.0135 |
| sonnet | 19 | 3 | 44.76 | 1.81 | 1139029 | 38567 | 207726157 | 9325775 | 3244149 | 127303 | 32.9 | 0.0156 |
| haiku | 3 | 0 | 0.59 | 0.04 | 227315 | 29726 | 9486091 | 899330 | 720880 | 98173 | 6.0 | 0.0760 |

Grand total (sessions with usage): 115.80 USD. Opus ~61%, sonnet ~39%, haiku ~0.5%. Cost tracks cache_read volume (context re-read per call) far more than output tokens.

## Top 10 by cost

| # | tag | model | cost | output | cache_read | cache_write | min |
|---|---|---|---|---|---|---|---|
| 1 | T2 | opus | 12.35 | 157233 | 27441502 | 484539 | 113.8 |
| 2 | PHB | opus | 11.75 | 120794 | 32982979 | 341005 | 44.4 |
| 3 | PHA | opus | 11.12 | 135971 | 28387230 | 339439 | 51.0 |
| 4 | HC | opus | 10.59 | 132307 | 27103596 | 314298 | 56.1 |
| 5 | PPD | sonnet | 8.97 | 192164 | 48720837 | 541736 | 78.9 |
| 6 | IP | opus | 7.40 | 86669 | 18596009 | 242833 | 29.9 |
| 7 | TC | opus | 7.14 | 82613 | 19119400 | 206744 | 102.4 |
| 8 | PI | opus | 4.32 | 53437 | 9378789 | 171488 | 36.5 |
| 9 | PFA | sonnet | 4.26 | 108169 | 21424239 | 257732 | 80.8 |
| 10 | SI | sonnet | 4.23 | 91580 | 17016250 | 403284 | 96.9 |

Note: haiku cw/cr is high because CI wrote 599k cache (5m-TTL writes 493k) vs 8.4M read.

## Turns / refusals (6 sessions sampled: T2, PHB opus; PPD, PFA sonnet; CI, BA haiku)

list_events kinds=["result"] returns very large payloads (~10-40 KB per event) and pages of 1-8 events, so counts are partial. Only first page read; user-kind call skipped.
- T2: first result num_turns=52 (one task-notification turn, 42 model calls). No permission_denials in visible page.
- PHB: results visible: 4 (num_turns 298, 5, 3, 3). permission_denials: 4 in first turn, 1 in second. Denied tool calls (no refusal text shown, only the denied command): `git checkout -b worker/... && cat docs/...`; `python3 - <<'EOF'` heredoc file edit; `cat >> Cargo.toml <<'EOF'` heredoc append; `python3 - <<EOF` test-file rewrite; `git fetch ... && git merge --no-edit origin/worker/pha-port-hdr-a` (worker said policy blocked merging another worker's branch; project rule: only lead integrates).
- PPD: list_events returned no data (empty page); not counted.
- PFA: result visible: 1 (num_turns 23). permission_denials: 1 (`python3 - <<'EOF'` heredoc edit to journey.rs/files_a.rs).
- CI (haiku): 6+ results visible, num_turns 1-8 each (subagent hand-back turns), no denials.
- BA (haiku): 1 result, num_turns 18, permission_denials: 1 (`python3 -I - <<'EOF'` heredoc script via Bash).
Pattern: worker denials are Bash heredoc file writes (same hook class as lead's) and cross-branch git merge.

Lead-side refusals (transcript-stats): 4x PreToolUse:create_session hook error; 3x PreToolUse:Bash "Blocked: hered(oc)"; 1x PreToolUse:Bash "Blocked: sleep".

## Lead transcript (1f6f47e0-f89c-43a8-8b42-d48f6498cec2.jsonl, today's session)

- calls 441, span 343 min; context mean 159K, max 258K, first call 40K
- context histogram (K): 0+:7, 50+:77, 100+:117, 150+:118, 200+:105, 250+:17
- cache_read 69.16M, cache_write 0.80M, output 285K (thinking 49K)
- output chars: thinking 422, text 51067, tool inputs 486525; gap median 8 s, max 1064 s, >300 s: 15
- cache-read share by class: tool results 37% (25.85M), fixed prefix 25% (17.79M), assistant output 23% (16.29M), reminders 14% (10.03M)
- tool calls / result bytes: Bash 236 calls / 247,618 B; ReadNotifications 61 / 207,745 B; create_session 42 / 39,807 B results but 120,310 B input; send_message 39; Write 27 (95,664 B input); archive_session 23 / 82,036 B results; AskUserQuestion 22; send_later 16; Agent 8 / 70,499 B; list_sessions 5 calls / 148,826 B results (largest single results 48.7K, 48.4K, 27K); ExitPlanMode 2 / 27,090 B
- reminders: queued_command 10 / 88,666 B; hook_additional_context 26 / 42,981 B; task_reminder 57 / 27,246 B
- Biggest token consumers by tool (result bytes entering context, re-read every call): Bash (247 KB), ReadNotifications (208 KB), list_sessions (149 KB), archive_session results (82 KB), Agent (70 KB). By input bytes: create_session briefs (120 KB), Write (96 KB), Bash (94 KB).

Other transcripts modified today:
- 3f789dbc-...jsonl (earlier lead, 00:24): calls 349, span 93 min, ctx mean 164K max 256K first 68K, cache_read 56.75M, output 120K; Bash 159 calls, ReadNotifications 51 calls (192 KB), archive_session 20 (73 KB), list_sessions 1 (48 KB).
- fba87605-...jsonl (lead, 73 MB, 00:57): calls 4345, span 2481 min, ctx mean 215K max 367K first 0K, cache_read 925.99M, cache_write 7.03M, output 1874K; Bash 2625 calls / 3.07 MB results, Read 104 calls / 2.05 MB, ReadNotifications 397 / 1.5 MB, archive_session 197 / 697 KB, create_session 225 / 641 KB input, list_events 53 / 647 KB.
Raw: /home/user/Stilra/.target/lead/transcript-stats-raw.txt
