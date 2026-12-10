# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- Branch `main` (lead works on main). Owner installs nothing until all three phases are done.
- Models (resolved 2026-12-10): basic `claude-haiku-5-5`, worker `claude-sonnet-5-5`, hard `claude-opus-5-5` / `claude-fable-5-2`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script = `scripts/dev/cloud-setup`, saved by owner). Workers report "env dead" on nix 403.
- Watchdog: 20 min send_later, `scripts/dev/watch.py`, re-arm only while workers run.

## Owner requests (open)
- ACTIVE PROGRAMME (approved 2026-12-10 02:00Z): `.agents/plan-refactor-2026-12-10.md` = binding owner decisions (section 2), facts, work packages. Strict order Phase 1 speed -> Phase 2 tokens -> Phase 3 refactor. Each phase gate: two-line result + next-phase question round; continue only after owner answers. New owner requests are queued unless blocking.
- Reports to owner: milestones and decisions only. Old "owner checks pending" list is dropped by the owner.
- OWNER 08:15: Phase 2 REOPENED = research-grade first-principles optimisation of the whole agent architecture, Anthropic + OpenAI (retrieval, memory, orchestration, tokens, tools, caching, provider-specific, deterministic execution; audit incl. old Phase 2; baselines; implement + benchmark; iterate; 300K stays). Effort ONLY medium (hook). No measurement-only reruns (08:02). Lead side ~1.36 B cache-read over ~12.4K calls (worker/p2-ledger 89f964b).

## Decisions
- Workers: cloud sessions (create_session, full SHA, outcome branch), never subagents; effort ONLY medium, never higher or lower (owner 08:20; hook-enforced); `permission_mode: auto`; tag stilra-perf. Tier: Opus/Fable for compositor, low-level/unsafe, security review; Sonnet otherwise; Haiku for measurements/inventories. Subagents `model: sonnet`. No spending cap; context/compaction settings untouched.
- One worker, one deliverable; concurrent when paths do not overlap. Owner reads only the lead; workers silent; messages <= 600 B.
- Phases 1-2 merge to main step by step. Phase 3 collects on pushed branch `refactor`; main takes blocking fixes only (merged across same day); switch by normal merge when full suite is green.
- Targets (4 vCPU): warm verdict < 60 s; merge < 5 min; full suite < 8 min incl. VM, real apps, perf cases; first command of new session -> first verdict < 2 min.
- Merge gate: lint + affected crate tests + mapped cases. Full suite at phase/stage ends. Known-red empty and 20/20 per case before Phase 1 ends.
- Agents build/test only the fastest-to-build profile; owner Nix build stays full release. Nix is the only install path.
- Nothing visual stored (no shots, reference images, plans, dumps in git); shots on demand into `.target`, sent in chat for visible design changes. The programme plan file is deleted at the switch.
- Harness: Rust rewrite now; test-only control channel (state/input via channel, looks via pixels); direct session boot; port by risk, lead decides drops with one-line reason; stand-ins per merge, real browsers/perf/VM in full suite.
- Renderer: Vulkan only + lavapipe for any no-GPU machine (shipped by Nix, VM-proven); tests leave the CPU path in Phase 1, code deleted in Phase 3 after mixed HDR/SDR, veiled capture, translucent HDR pointer are on Vulkan. Nested backend deleted. GPU loss continues on lavapipe.
- Third-party crates allowed, lead decides and records; never where own code is or can be faster. 500-line file limit. All Python -> Rust except tiny bootstrap. Test switches compiled out of release.
- Removal inventory: batches with lead suggestion, owner answers; nothing deleted without it. All packages, Xwayland, HDR, capture, `stilra hdr`, profiler stay.
- Issue report: `stilra report` + hotkey beside profile key; `~/stilra-report-YYYY-MM-DD-HH.MM.zip`; whole current session deduplicated logs + system facts; 7-day log retention; profile key same slim format.
- B-HDR: SDR content looks identical in HDR mode; native gamut default; KWin defaults.
- Security reviews by lead; degraded worker: archive + fresh brief. Lint the staged squash BEFORE commit; use `scripts/dev/merge`.
- Attribution: never add trailers; hook installed. Empty commit 2765ba9 "x" on main is a lead mistake; leave.
- OWNER 02:20: harness = two tiers. Tier 1 in-process (compositor + test clients in one test process, frozen clock, one process per case) for most cases; tier 2 sandboxed real-binary boot for about 5-10 cases (boot, greeter->session, crash/restart, D-Bus services, real apps). wm gets a library target early (WP 1.1). Supersedes 'fresh sandbox + compositor per case'.
- OWNER standing: 'as many agents as you want'; 'full permission to do what you recommend, do not wait for my approval' (incl. phase gates; record decisions); 'do not report until Phase 1 is done'; context stays 300K, never lower it or touch compaction; Phase 2 'very in-depth'.
- OWNER 07:20 UI: every UI component in ONE crate `stilra_ui` (none in `stilra_app`/apps); reuse before new design (design-language.md 'Component reuse', plan section 2, d523600e). Phase 3: ONE Opus agent inventories all UI components, moves strays, merges mergeable ones into a documented library, then a lint check; dispatch after CD lands; merge list to lead first.
- CD (Opus) session_018eWcZ9L1rEco7pN7e1fevb worker/cd-consent-dialogs: redesign ALL prompts frosted/minimal/cohesive from one shared dialog shell in stilra_ui: portal dialogs, compact sound card removed (icon opens full menu), Files pop-ups, polkit, lock, greeter. On 'CD done': lead renders before/after shots, sends in chat; security review of polkit/lock/greeter; PPD panel_sound + TA lock/polkit cases may need updating.
- LANDED 12-10: FK 486f2cd3, IP bd42ea58, NI 22eed831 (full gate 1267 s), SI 6c9ddaed, FL efa23e6e, FL2 caa0b1b6 (gate 1203 s, 0 failures), P20 63718db8 (token baseline docs). Archived: IP FK NI SI FL FL2 B0 PFB.
- HF 665a79b DID NOT LAND 07:14: hdr-parity fails on both renderers (native gamut grey: HDR -> (101,93,76) vs SDR (101,88,69)); main passes. HF (Opus) session_018eWcZ7rdo2uL4zN116dLES fixing -> 'HF fix <sha>' -> queue. Then 'HF2 go': DECISION default sdr-gamut -> native after ports land. STALE known-red (all pass now): panel-dashboard, hdr-banner, windows, files-viewer, hdr-brightness -> remove in 1.11.
- PI (Opus) session_018eWcZAjsavJQSontj3WQrs worker/pi-port-integrate = SINGLE landing of TC+HC+T2b+all ports (HC conflicts alone). eb3604f = main+SI+PFA2+PFB+PNT+PPD3+PWM2+PHA+PHB+T2b+TA: 132 Rust journey cases x20 on 4 threads 20/20 in 209 s. Told: merge TD, report 'PI checkpoint <sha>' -> lead lands it (message file like .target/lead/hc-msg.txt), PI merges main back; later tips = second squash. Pending into PI: TC3 139bed8f (sent), PFB3, PWM3, TA2, TB.
- LIVE: PFB3 session_018eWcZ8u6APfR7rxkgG5DuK worker/pfb3-files-b-second (base PI tip; easing by clock stepping, browse, inspect_menu, verify_default) | PWM3 (Opus) session_018eWcZ6XBV48ukwDo5TsLRk (real Xwayland x4, rest of windows) | TA2 (Opus) session_018eWcZ7cxmWWxUMopG6mnts (lock, greeter-login, polkit rest) | TB (Opus) session_018eWcZ92uhkR6jhz2tWQVZf (portal, file-chooser, webrtc-share, firefox) | P22 session_018eWcZ6bDKjinKNjd51HsMU worker/p22-fewer-calls. Each '<TAG> done' -> tell PI.
- DONE, idle: TC3 session_018eWcZ8VGwW4xoRYHuoXDWe, TD session_018eWcZ8wNLHepkEgDAKCqQt, PPD session_018eWcZARfT9q4AxLRVEuTd7, PFA session_018eWcZ6D73CF7qL1kgRZwnF, PNT session_018eWcZACMWPdTvXuzhbpSAN, PHA session_018eWcZ8okgtPmH1LPM9MfLg, PHB session_018eWcZ7dYzHsT49Yontd9mp, TC session_018eWcZ6LYWmiX6pfsFvrS7h, HC session_018eWcZ8GsKWAVBrHJtEQeWY, T2 session_018eWcZ7Gs3ag85T31jVL3Uq: archive after PI lands.
- MERGE QUEUE 07:20 (background, one at a time): land-wave11.sh GB 3229b6f (full gate 788 -> 510 s warm, GATE_CPU_SPLIT=1 restores) -> land-q P21 e46d36e -> land-q P23 29c1db6. Generic: `bash .target/lead/land-q.sh TAG BRANCH "perf-doc text" [merge args]`. AFTER P23 lands: `scripts/dev/merge --queue B.. --tag T..`, `merge --status`, `scripts/dev/lead-event` instead of land-*.sh and pending-events.txt.
- PHASE 2 (started in parallel, owner 'start it now'): baseline .target/lead/phase1-tokens.md (31 sessions $115.80, Opus 9 = $70.46); cost = cache reads, quadratic in calls. P25 (Opus) session_018eWcZ99wsSSgC2iNHf1Mp2 done 0585536 (context-pack.py, token-proof.py): levers = tier by area (Sonnet for port/HDR-case work, -12.8 %), packages <= 150 calls (-21 %), facts in brief (~35 calls); lead.md at 7500/7500 B. After P20+P23 land: tell P25 to merge main, then queue. WP 2.5: token-proof.py prepare TAG; 2 Opus control reruns first.
- Lead facts: avoid list_sessions (149 KB) -> get_session per id; commit lead edits at once (merge refuses a dirty tracked tree; gate runs in a scratch worktree, main may move by non-overlapping commits); never ask a worker to merge another worker branch (permission layer refuses, PFB blocked twice) -> fresh session on the wanted base; tell workers 'do not stop to ask'. B0: cold start ~232 s vs 120 target. PFB easing drop refused; tagged sRGB decode intended.
- NEXT: (1) land PI checkpoint, relay tips, archive idle workers; (2) HF fix, HF2 go; land GB, P21, P23, P25, P22, CD; (3) WP 1.11-1.14: known-red empty, delete Python suite + worker/* branches, full suite in 8 min, test policy, re-measure; (4) Phase 1 result to owner (two lines), continue on own recommendation; Phase 2 WP 2.4 rules, 2.5 proof, gate; (5) watchdog every 20 min.

## Workers
- Live only; branch worker/<name>; verify with `scripts/dev/watch.py`. Briefs need the lead.md YAML keys (hook checks `acceptance:`), full SHA, no shared-rule repeats.
- Lead rules: merges in background with `timeout 7200000`, one journey run at a time; clone not shallow; new crates/wm files need journey-paths.toml entries on main first; strip worker attribution trailers (`--message-file`); keep this file < 12000 B or every merge lint fails (context budget); a gate failing on a Python case: run it alone on main AND on the branch before blaming load (files-viewer was a real TC regression).
- MERGED 08:00: GB 9f33c5ab, HF 77a60e82 (night-light HDR tint fix), P21 6f566c04, P23 1ace6ad2, P25 49657923, P22 f14a74af. Newer state: .target/lead/journal.md.
- P2R wave 08:20 base 64c45fce, Opus medium, tag p2r: AU session_018eWcZA2PUy9XuBahqP9Sb4 worker/au-token-audit | RS session_018eWcZ6cdeYzfz34UMbSTyF worker/rs-provider-adapters | RX session_018eWcZ7JzXTN8sLgs7oJKyP worker/rx-code-retrieval | OB session_018eWcZ9aNZ5rb97TiGjYxXF worker/ob-orchestrator. Phase 1 still live: PI session_018eWcZAjsavJQSontj3WQrs (viewer_slide proof -> checkpoint -> merge TC3 PWM3 TA2 TB PFB3), CD session_018eWcZ9L1rEco7pN7e1fevb. 8 proof sessions archived.

## Queued
- JS leftovers -> 1.11: profile_case.py sleep(5); vclock windows re-add; P3R panic digest lost.
- After the programme (owner perf round): C2b, M1 lazy dumb buffers, P7 C1b default on, wm startup 289/378 ms.

## Open review notes
- F2 remove_elevated parent swap race (low); verified_tool accepts root-owned sticky dirs. LGN-01: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit fb8d4be7 not independently re-reviewed.
- Real-GPU/hardware behavior is unverified throughout (owner builds only after Phase 3); state it in affected commit bodies.

## Known failures
- Base-red in cloud: lock journeys (both renderers); sw files-ops, sw panel-dock per JS (unverified on lead checkout).
- Load flakes: webrtc-share sw portal_button cancellation; panel-dashboard vk scroll-settle/calendar reveal; launcher sw; panel-dock gap frames; windows x11_activation; files-ops pin_by_drag under 4 parallel journeys; vk polkit once; hdr-parity sw 3/60; vk windows/files-viewer/hdr-brightness pass on rerun. Run flaky journeys alone before blaming a merge.
- `gate --changed` may not finish in the sandbox: workers run targeted gates; lead re-runs at merge. scripts/profile/evaluate.py 2 fails.
- Lead disk: allowance ~70 GB; full at 05:35 (builds failed 'No space left', first bisect void). Freed 21 GB by deleting .target/flow/incremental and .target/lead/gate-wt/.target/flow/incremental; scratch worktrees each cost a full target dir: remove them after use, run them with CARGO_INCREMENTAL=0, check df before gates.

## Next actions
