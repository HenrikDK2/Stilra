# AR plan: agent instructions (2026-12-09), base 5eac97f

Stage A, research only; no rule edits. Builds on TK (`.agents/plan-token-usage-2026-12-09.md`, merged tooling); does not redo it.
Units: tok = B/3.7 prose, B/3.9 JSON. "measured" = this worker's own transcript (`~/.claude/projects/-home-user-Stilra/<id>.jsonl`,
same env/harness v2.1.341 as every worker), git, or files; "est" = derived. Per-call cost = resident context (TK 1b.2), so a token
removed from the fixed context saves `tok x calls` cache reads.

## 1. Where the always-loaded context comes from (measured)
| Block | B | tok | who | when |
| --- | --- | --- | --- | --- |
| Harness system prompt | 17096 | 4.6K | all | call 1 |
| Built-in + connector tool schemas (20 tools) | 69099 | 17.7K | all | call 1 |
| Skill listing (31 skills; 25 of them are already `Skill(...)`-denied yet still listed) | 17995 | 4.9K | all | call 1 |
| Agent-type listing, docs-connector MCP instructions, deferred-tool names, env | ~9300 | 2.4K | all | call 1 |
| **claude-code-remote MCP tool definitions, surfaced in full (35 tools)** | **98677** | **25.3K** | all | **call 2** (server connects after call 1) |
| AGENTS.md via CLAUDE.md import | 1704 | 0.46K | all + general-purpose subagents (Explore/Plan skip it) | call 1 |
| Brief (assignment YAML + header) | ~2500-3500 | ~0.8K | worker | call 1 |
| worker.md (read once) / lead.md (read once) | 3309 / 5796 | 0.9K / 1.6K | role | early |
| Lead SessionStart: header + handoff | ~10.9K chars | 2.9K | lead | start/resume/compact |
Measured context: call 1 = 33.7K, call 2 = 65.5K (+31.8K: remote tool defs 98.7 KB + tool_hosts_notice 2.8 KB + one tool result).
TK's T1 "first-call ctx" probe could not see the remote block (it lands at call 2) — that is why its trigger/repo-tool denies
showed "no extra". Repo-written instruction text is ~4-6 % of the fixed context; the harness tool surface is ~65 %.

Remote tool sizes (B): create_environment 11734, update_environment 10864, create_trigger 7052, request_credential 5795,
update_trigger 5575, create_session 5381, send_message 4616, get_environment 4366, add_repo 3643, request_computer_folder 3228,
list_computer_folders 2962, list_triggers 2936, list_sessions 2740, switch_environment 2647, list_events 2632, send_later 2606,
read_documentation 2426, confirm_repository_trust 1927, delete_trigger 1552, get_session 1428, fire_trigger 1408, others < 1.3K.
Built-ins (B): Agent 8881, Bash 8129, AskUserQuestion 6154, SendUserFile 5354, Grep 4320, ReadNotifications 4179,
SuggestPluginInstall 3868, ListAgents 3566, Skill 3372, Read 3263, SearchPlugins 3258, SuggestSkills 2626, ToolSearch 2563,
ShowOnboardingRolePicker 1949, docs connector batch/guide/update 3004.

## 2. Baseline vs after (fixed tokens resident on every call; from call 2 on)
| Role | Today | After T2+T3+T4 | After + R-items (repo text) |
| --- | --- | --- | --- |
| Worker | ~65.5K (measured) | ~38K | ~37.5K (AGENTS -120, worker.md -270 tok) |
| Lead | ~68-70K (est: worker + lead.md + handoff) | ~41K (keeps 10 lead remote tools, AskUserQuestion, SendUserFile) | ~40K |
| General-purpose subagent | own prompt + AGENTS.md 0.46K | unchanged | 0.34K |
| Explore/Plan subagent | own prompt, no CLAUDE.md | unchanged | unchanged |
Fleet effect (est from TK 1b.1: ~59 workers x ~150 calls, lead ~3050 calls/day): ~27K x ~12K calls ≈ 320M cache-read tok/day
(≈ 15 % of fleet+lead reads, TK 1b.1 totals); plus every session reaches the 224K compaction trigger ~27K later.

## 3. Proposals (ranked by saving x confidence)
Columns: evidence | saving per role | risk | verify | effort. "Lead dec" = needs lead go; "OWNER" = owner decision.

### T2 Deny remote tools no role uses (`.claude/settings.json` deny) — lead dec (lead.md: owner controls settings)
- Deny 23: create/update/get/switch_environment, list_environments, create/update/get/fire_trigger, request_credential, add_repo,
  list_repos, register_repo_root, confirm_repository_trust, list/request_computer_folder, read_documentation, watch_url,
  unwatch_url, subscribe/unsubscribe_pr_activity, unarchive_session, set_session_title. Keep 12: the 10 lead allow-listed tools
  plus list_triggers, delete_trigger (watchdog cleanup).
- Evidence: §1 sizes; no flow uses them (grep `docs/ scripts/` in B before commit); docs: a bare tool deny "removes the tool from
  Claude's context entirely" (code.claude.com/docs/en/permissions, via research digest); TK measured a deny removing Artifact live.
- Saving: 72021 B ≈ 18.5K tok/call, worker + lead.
- Risk: env/credential/PR tools unavailable to agents — they are owner actions anyway (secrets, network = owner). Narrows only.
  If a need appears, the lead removes one line. Caching: denies change only at session start (settings read once).
- Verify: lead's next `create_session` (any task) — `get_session` `context_usage.used_tokens` after ≥3 calls vs 65.5K here;
  tool list in its first `list_events`. Rollback = revert one commit. Effort XS.

### T3 Deny built-ins/connector no role uses — lead dec
- ListAgents, SearchPlugins, SuggestPluginInstall, SuggestSkills, ShowOnboardingRolePicker, `mcp__1a59c906-04da-521d-bda7-7f71b9f9e01c`
  (the claude.ai docs connector: no flow uses docs; its server instructions 2.2 KB may persist — measure).
- Saving: 18271 B ≈ 4.7K tok/call, all roles, from call 1. Worker-only candidates (AskUserQuestion 6.2 KB, SendUserFile 5.4 KB:
  workers never contact the owner) cannot be split per role in a shared settings file: not proposed (see Rejected).
- Risk: none for flows (grep first). Verify/effort: as T2, XS.

### T4 Hide unused skills from the listing (`skillOverrides: {name: "off"}`) — lead dec
- Evidence: §1: 25 of 31 listed skills are `Skill(...)`-denied in settings.json yet still listed in this session (deny blocks the
  call, not the listing). Docs: `skillOverrides` "off" hides a skill from the listing; each entry ≤1536 chars, budget 1 % of window
  (code.claude.com/docs/en/skills). Unverified: key support in CLI 2.1.341 → test first.
- Change: `skillOverrides` "off" for all 31 (none is used by any flow; the lead may keep any it names). Keep the deny lines.
- Saving: ≤18 KB ≈ 4.9K tok/call, all roles. Verify: fresh session `skill_listing` attachment bytes (transcript) or ctx at call 1.
  Fallback if unsupported: `disableBundledSkills` covers only bundled ones. Effort XS.

### R1 Bootstrap into tooling, not brief text (cut a failing brief line + 2 worker.md rules)
- Evidence: every brief's line 1 `scripts/dev/cloud-nix-prep && git branch -f main origin/main` (handoff Base) failed in this session:
  `fatal: not a valid object name: 'origin/main'` (fresh clone fetches only the source revision; fetch depth 50, not unshallowed).
  `just start` then reported "1 behind main" only because I fetched by hand. Commit-msg hook install is a manual worker.md step.
- Change: `scripts/dev/start.py` (existing; edit listed here) fetches `origin main`, sets `main` to FETCH_HEAD when not checked out,
  installs `scripts/hooks/commit-msg` when missing/stale, and prints one line per action. Brief header becomes `scripts/dev/cloud-nix-prep`.
  worker.md drops: "if Nix fails ... cloud-nix-prep once and retry" (header covers it), "Install `cp scripts/hooks/commit-msg ...`",
  "never Co-Authored-By or tool attribution" (hook strips it; `check-attribution.py` lints).
- Saving: ~280 B worker.md + a failed call per worker; removes a recurring red first command. Risk: start.py runs git fetch (network);
  failure prints one line and continues. Verify: run `just start` in a fresh clone (`git clone --depth 1 --single-branch` into scratchpad):
  main set, hook present; rerun is a no-op. Effort S.

### R2 Enforce "gates green before done" in the worker Stop hook
- Evidence: lead history: "BD sent back for lint", "PF1 gates sent back", "HT merge gate FAILED on squash" (5eac97f); worker.md
  rule exists as prose only. Gate pass cache already keys passes by clean tree (`scripts/dev/gate_cache.py` `lint_passed`).
- Change: `worker-stop-guard.py` accepts `done <sha>` only if the gate cache records a lint pass for HEAD's tree, else names the
  command (`scripts/dev/dev just gate --changed`); `- [~] gates: <reason>` in the brief overrides (docs-only/no-nix cases).
  worker.md "Gate: ... (exit code, never `tail`)" shrinks to the command.
- Saving: send-back round trips (each = lead review + worker resume, est 0.5-2M tok). Risk: false block when cache is disabled
  (dirty tree is already refused) — override exists; Stop-hook block cap (8) prevents deadlock. Verify: test-hooks.py cases:
  done without pass → block; with recorded pass → allow; with `- [~] gates:` → allow. Effort S.

### R3 Lead SessionStart exceeds the 10,000-char hook cap → handoff truncated to a 2 KB preview
- Evidence: docs: additionalContext "capped at 10,000 characters", overflow saved to a file, model gets path + first 2,000 chars
  (code.claude.com/docs/en/hooks). Handoff now 10574 chars + ~350 header > 10,000; it was 13-39K chars most of 12-08/09
  (git history). TK lead data: 46 handoff injections = 172 KB ≈ 3.7 KB each — consistent with preview-only, not 10-38 KB.
  The lint cap is 12000 B, above the harness cap.
- Change: `check-context-budget.py` HANDOFF_BYTES 12000 → 9000 (header + slack under 10,000 chars); `reload-instructions.py` if
  over 9,500 chars injects the Base/Owner/Decisions/Workers/Next sections and the file path, never a silent preview.
- Saving: correctness (lead resumes with full live state). Risk: lead must prune 1.6 KB now — lead dec (lead owns the handoff).
  Verify: hook test with a 12 KB fixture → output ≤10,000 chars and names the path; current handoff → full text. Effort S.

### R4 create_session format rules → PreToolUse check (lead.md text shrinks)
- Evidence: HT session (`get_session`): `configured_model: "sonnet"` although lead.md requires "exact latest ID (confirm configured_model)".
  Text rule violated; the guard already intercepts create_session.
- Change: `session-revision-guard.py` also refuses a call without `outcome_branch`, `permission_mode: "auto"`, `stilra-perf` tag,
  or with an alias `model` (must start `claude-`). lead.md Dispatch drops the format clauses it enforces ("full base SHA ... pushed
  first", "confirm configured_model", "permission_mode: auto (never inherit; confirm)", "tag stilra-perf"), keeps the model *policy*.
- Saving: ~250 B lead.md; removes a confirm step per dispatch. Risk: blocks a legitimate odd dispatch → message names the field.
  Verify: test-hooks.py allowed/blocked cases. Effort S.

### R5 Trim worker.md (3309 → ~2300 B) — every removed rule mapped (§4)
Remove duplicates of AGENTS.md, hook-enforced text, and paragraphs used only when a brief asks (release baseline builds → verification.md
Build profile, on demand). Keep: ownership, scoped commits, reproduce/callers, failing-first, silent rule, handoff report, ≤600 B.
Rewrite "Silent" so it covers the harness "say a few words" reminder (observed 5x in this session): "one status line, no prose".
Saving ~270 tok per worker. Effort S.

### R6 Trim AGENTS.md (1704 → ~1250 B), loaded by every session and subagent
- Evidence: Gloaguen et al. 2026 (arXiv 2602.11988): context files raise cost >20 % and "do not generally improve task success";
  agents follow them, so unnecessary requirements make tasks harder; useful for non-standard practices. Anthropic best practices:
  every line costs attention; zero-exception rules belong in hooks.
- Change: drop "wait, don't poll" (token-guard `polling` + harness sleep block), move the lead-only chat clause ("owner reads only
  the lead") into lead.md, compress the reply-style sentence. No change to ownership/security/approval/acceptance lines.
- Saving ~120 tok x every call of every session. Risk: low; intent map §4. Effort XS.

### R7 Staged briefs need a "waiting for lead" state
- Evidence: this brief (A: "wait for AR go"); worker-stop-guard knows only done/blocked, so a worker must write `blocked:` for a
  non-blocker, and watch.py/lead read it as blocked. Change: accept `waiting: <message sent>` (no push check); watch.py shows it.
- Overlap: watch.py is TK's merged tool → ask lead. Effort XS.

### R8 Contradictions to resolve — OWNER (not changed by AR)
- Independent acceptance: verification.md says "Lead arranges fresh reviewer and trusted isolated runner"; lead.md Merge says the lead
  re-runs gates; handoff Decisions "Security reviews by lead unless owner allows a reviewer" vs lead.md Review "independent
  security/bug review worker before merge". Proposal: owner picks one wording; AR edits only after ruling.
- Attribution: harness system prompt asks for Co-Authored-By; repo rule + hook strip it. Hook wins; no text needed (R1).

## 4. Intent map (every removed/reworded rule)
| Removed text | Where intent lives after |
| --- | --- |
| worker: "if Nix fails ... cloud-nix-prep once" | brief header line + dev wrapper's 403 message (TK 7939fa0) |
| worker: install commit-msg hook; "never Co-Authored-By" | start.py installs (R1); commit-msg strips; check-attribution lint |
| worker: "Gate ... exit code, never tail" | Stop hook requires recorded gate pass (R2) |
| worker: "Never poll with sleep"; AGENTS "wait, don't poll" | token-guard `polling()` refusal; harness blocks foreground sleep |
| worker: "Prefix commands with scripts/dev/dev" | AGENTS.md (kept once) |
| worker: release-baseline paragraph | verification.md Build profile (on demand); brief asks when needed |
| worker: explore/read helper sentence | token-guard refusal names them on first violation; kept as 1 short line |
| lead: SHA pushed / confirm model / auto mode / tag | session-revision-guard checks (R4) |
| AGENTS: "owner reads only the lead" clause | lead.md Owner |
Not touched: ownership, security, owner approval, independent acceptance, one-deliverable, test rule, design-language rule
(git history: trimming b052f16 lost design-language rules → 3 owner rejections of F4; restored 53308c1 — reason to map every cut).

## 5. Online sources (fetched by research subagent; quotes near-exact)
- Memory: https://code.claude.com/docs/en/memory — imports load eagerly ("imported files load together"); "<200 lines ... longer files
  reduce adherence" (guidance, unmeasured); `.claude/rules` with `paths:` load on demand.
- Skills: https://code.claude.com/docs/en/skills — descriptions always loaded, bodies on invoke; `skillOverrides` off/name-only.
- Hooks: https://code.claude.com/docs/en/hooks — 10,000-char cap on additionalContext/stdout, 2,000-char preview on overflow.
- Permissions/settings: https://code.claude.com/docs/en/permissions , /settings — bare deny removes tool from context.
- Subagents: https://code.claude.com/docs/en/sub-agents — subagents load CLAUDE.md/AGENTS.md except Explore/Plan; `omitClaudeMd`.
- Best practices: https://code.claude.com/docs/en/best-practices — delete what Claude does right unaided; emphasis over-applies;
  unbreakable rules → hooks.
- AGENTS.md: https://agents.md ; Codex: 32 KiB `project_doc_max_bytes`, nearest file wins.
- Measured: arXiv 2602.11988 (context files +20 % cost, no success gain); arXiv 2507.11538 IFScale (68 % at 500 instructions, early bias);
  arXiv 2307.03172 (middle of context degrades). Opinion: Anthropic "Building effective agents", "Writing tools for agents".
Unverified: `skillOverrides` in CLI 2.1.341; deny removing surfaced MCP definitions (TK saw it for built-ins); task-reminder suppression.

## 6. Rejected
- Per-role settings (deny AskUserQuestion/SendUserFile/create_session for workers): one shared `.claude/settings.json`; settings.local
  written by a hook would load after session start. Revisit if the harness gets per-agent tool lists.
- Deny TaskCreate/TaskUpdate to stop "task tools" reminders (TK: 488/267 KB on lead): docs say newer models omit task tools unless
  opted in, yet this session lists them deferred and gets the reminder; suppression by deny unverified → measure in the T2 probe first.
- Moving rules into skills or `paths:` rules: rules here are role-wide, not path-scoped; worker/lead docs already load on demand.
- Shrinking briefs.md/task-routing.md/docs-maintenance.md: on-demand, 0 always-loaded cost.
- Compact window: owner-set 300K; untouched.

## 7. Stage B order (one commit each; `scripts/dev/dev just lint` + `python3 scripts/hooks/test-hooks.py` per commit)
T2+T3+T4 (one settings commit: settings edits bust caches once) → R3 → R1 → R2 → R4 → R6 → R5 → R7 (if lead allows watch.py touch).
Before/after: bytes per file, context-budget output, hook tests with real blocked/allowed cases; context at call 2-3 of the next
lead-dispatched session vs 65.5K baseline (lead runs the probe; workers cannot create sessions).

## 8. Plan2 (owner follow-up): evidence and stage-C proposals
Sample: 9 sibling worker sessions (P8, P2 full; HA, VP, JS, HT, P3R, NT, C3 tails), ~1306 events, 453 tool calls; 7 Sonnet,
2 Opus. Briefs n=2 (P2 2908 B, P8 ~3.2 KB; lead create_session inputs too deep to page). Counts from tails are lower bounds.

### 8a Rule adherence (measured)
| Rule | Adherence | Enforced by | After stage B |
|---|---|---|---|
| Silent (no chat prose) | ~0/9: 100 text blocks, 32.5 KB (3-21/session); only `waiting` turns comply | text | R5 names harness reminders; H2 |
| Lead message ≤600 B | 3/9 finals (HA 2432 B, HT 757, P8 751, NT 729, C3 651, VP 615) | text | H1 |
| `git commit -- <paths>` | 4/19 (79 % use `git add && commit`) | text | H3 |
| `roadmap:` line | 7/19 (wip commits omit) | lint at merge | H3 |
| No attribution | 17/19 | commit-msg hook (R1 installs it) | done |
| No heredoc writes | 14 refusals / 7 sessions, ~390 B each, 1 wasted turn each | no-heredoc hook | H4 |
| No sleep polling | 4 refusals (HA, JS); both then tried Monitor | token-guard | H5 |
| Judge gates by exit code | ~80/130 gate calls piped to `tail`; `just gate` run 0 times | text | R5 removed brief conflict; H6 |
| Brief checklist first | P2 yes; JS/NT/C3 late; P8 never (26 calls) | Stop hook, only once the file exists | H7 |
| `scripts/dev/dev` prefix | ~110 uses, 0 bare cargo/nix | text | ok |
| read.py / explore.py | 4 / 0 uses vs ~200 cat/sed/head | text | D3 |

Pattern: hook-enforced rules hold; text-only output-control rules (silence, size, commit form) fail. Matches Harness-IF
(output-control 70.9 % vs workflow 76 %; rules against model defaults −5.8 pt).

### 8b On-demand docs: read frequency × size
Read: worker.md 1×3.3 KB/session (P8 via `cat | head -60`, truncated); performance.md 4× (P2); lead `just section lead.md
Watchdog` per fire (~600 B). Never read in the sample: verification.md (3.5 KB), briefs.md (2.1), task-routing.md (1.8),
docs-maintenance.md (1.9), dev-shell.md (1.5), design-language.md (9.2, UI only). Unread docs cost 0 tokens, but their rules go
unseen: whatever a worker must obey belongs in worker.md, a hook, or the brief.
- D1 Merge briefs.md into lead.md "Assignment format" (lead-only reader, one fewer hop); offset with text R4 moved into the
  dispatch hook. Lead decision.
- D2 No merge for verification/task-routing/docs-maintenance: role docs link exact sections; merging raises read size of
  docs nobody opens.
- D3 Drop the explore.py/read.py mention from worker.md if usage stays ~0 in the next sample.

### 8c Hook refusals and tool output per session
Stop "brief not finished" avg 1161 B ×6 (JS 1557) → R7 cut the fixed part 486 → ~210 B; generic "uncommitted changes" 146 B ×9;
heredoc ~390 B ×14; sleep ~345 B ×4. `just start` nix 403: 1.87 KB ×4, then ~5 turns and ~9.7 KB to recover via cloud-nix-prep.
Tool-result bytes/session 10-106 KB (P2 106, HA 58, P8 48, HT 40, JS 38); gate output is small only because of `tail`.
Compaction summary 18.5 KB (HT). token-guard false positives (AR, twice): a commit message and a heredoc body appending this
section were refused as polling; the sleep refusal text itself recommends Monitor.

### 8d Briefs
~750 B of ~3 KB (25 %) is boilerplate repeated in both: env-dead instruction (~175 B), gate syntax + "never just gate --changed"
(~190 B; contradicted worker.md, fixed in R5), push cadence "wip every 30 min" (~150 B; worker.md says milestones), attribution +
Perf-doc (~170 B; hook/lint enforce), `report:` line (46 B). First line `git branch -f main origin/main` failed in fresh clones (R1).

### 8e Online evidence (primary sources)
- arXiv 2602.11988 (AGENTS.md eval): LLM-written files −0.5 pt SWE-bench, −2 pt CTXbench; developer-written +2.4 pt CTXbench, no
  gain for Claude Code; cost +20-23 % (Sonnet 4.5 1.30 → 1.51). → short, non-obvious rules only.
- arXiv 2507.11538 IFScale: at 500 instructions Sonnet 4 42.9 %, Opus 4 44.6 %, 3.7 Sonnet 52.7 %; omissions dominate.
- arXiv 2604.11088: guardrails beat guidance; negative constraints help, positive directives hurt; random rules ≈ curated
  (+7-14 pt); "do not refactor unrelated code" ≈ +20 pt.
- arXiv 2608.11727 Harness-IF: compliance 83.1 % for rules in a tool description, 79.1 % project file, 73.6 % system prompt;
  workflow rules 76 %, output-control 70.9 %.
- arXiv 2609.14992 MTAC-IFBench: policy-file rules decay least over turns.
- code.claude.com/docs/en/best-practices: must-hold rules → hooks. anthropic.com/engineering/multi-agent-research-system: brief =
  objective, output format, tools, boundaries. code.claude.com/docs/en/agent-teams: disjoint file ownership.

### 8f Stage-C proposals (not implemented; lead/owner pick)
- H1 PreToolUse on `send_message` in briefed workers (`.target/worker/brief` exists): refuse >600 B, state the byte count.
- H2 Silence cannot be hooked (assistant text is not a tool call). Keep R5 wording, re-measure; if still ~0 %, stop spending
  rule text on it.
- H3 guard_git: briefed workers' `git commit` without `--` paths refused; commit-msg hook refuses a missing `roadmap:` line.
- H4 no-heredoc refusal ≤200 B, leading with "use Write/Edit".
- H5 Deny Monitor (lead uses send_later, workers the waiting file); sleep refusal names `.target/worker/waiting` instead of
  Monitor. Owner decision (settings).
- H6 Gate recipes print a ≤5-line pass/fail summary and log to `.target/logs/`, so `tail` buys nothing.
- H7 Workers that never write `.target/worker/brief` escape the Stop guard (P8): start.py writes a stub brief for workers, or the
  dispatch hook requires the prompt to carry `acceptance:` for start.py to copy. Investigate.
- H8 token-guard: strip `-m` messages and heredoc bodies before the polling regex.
- B1 Brief = YAML keys only (lead.md says so); dispatch hook warns above 2.5 KB or on known boilerplate ("env dead",
  "attribution", "never just gate"). ~750 B/worker call saved, conflicts removed.
- B2 start.py runs cloud-nix-prep itself on a nix 403 and retries once: ~5 turns / ~9.7 KB saved per affected session.
- Lead notes: brief header can shrink to `scripts/dev/cloud-nix-prep`-free once B2 lands; lower HANDOFF_BYTES 12000 → 9000 with
  the next handoff prune (R3 fit() keeps SessionStart ≤9800 chars meanwhile).
