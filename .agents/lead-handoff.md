# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- 12-11 00:40: main 23d0e121f = 1a68d7e8c (bench-stress main-thread span table; perf docs require online research) + 1b16b02b0 (CPU: full-damage shm commits take the udmabuf GPU copy instead of the CPU row diff; owner profile 23.47 had diff 69% of sampled wm CPU + 23% kernel) + 041ab2c4a (profile: process-cpu findings name sampled hot function/thread/kernel share; JSON split to libs/support/json) + 23d0e121f (greeter cursor: bundled Sunity always appended to XCURSOR_PATH). Gate --changed ok.
- 12-10 23:50: main 25acfb3df = 7de8477fd (focus lag: placed shm corner detection from buffer blocks; readable config errors; crash report covers crashed session; report writer moved to wm-session) + 25acfb3df (`just bench-stress`; tables moved to tools/tables). Gate --changed ok on both.
- Branch `main` (lead works on main) = refactor merged (a8ec70aba, 2026-12-10). All three phases done; owner may install. Tooling is Rust: stilra-dev, stilra-bench, stilra-launch, stilra-profile; hooks via scripts/hooks/run.sh. Branch `refactor` is merged and no longer used.
- Models (resolved 2026-12-10): basic `claude-haiku-5-5`, worker `claude-sonnet-5-5`, hard `claude-opus-5-5` / `claude-fable-5-2`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script = `scripts/dev/cloud-setup`, saved by owner). Workers report "env dead" on nix 403.
- Watchdog: `scripts/dev/orchestrate run` in background while workers run; no send_later.

## Owner requests (open)
- ACTIVE PROGRAMME (approved 2026-12-10 02:00Z): `.agents/plan-refactor-2026-12-10.md` = binding owner decisions (section 2), facts, work packages. Strict order Phase 1 speed -> Phase 2 tokens -> Phase 3 refactor. Each phase gate: two-line result + next-phase question round; continue only after owner answers. New owner requests are queued unless blocking.
- Reports to owner: milestones and decisions only. Old "owner checks pending" list is dropped by the owner.
- OWNER 08:15: Phase 2 REOPENED = research-grade first-principles optimisation of the whole agent architecture, Anthropic + OpenAI (retrieval, memory, orchestration, tokens, tools, caching, provider-specific, deterministic execution; baselines; implement + benchmark; iterate; 300K stays). Effort ONLY medium (hook). No measurement-only reruns (08:02). Lead side ~1.36 B cache-read over ~12.4K calls (worker/p2-ledger 89f964b).
- OWNER 08:50 (repeat): NO handoff, rotation or compaction before 300K, lead or workers; never propose it. Docs fixed.
- OWNER 12-10 22:xx: "Always merge with main": lead merges finished, gated session-branch work into main (no-ff) and pushes main without asking. Push hook keys on the current branch: `git checkout main` in its own command first.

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
- HF 665a79b DID NOT LAND 07:14: hdr-parity fails on both renderers (native gamut grey: HDR -> (101,93,76) vs SDR (101,88,69)); main passes. HF (Opus) session_018eWcZ7rdo2uL4zN116dLES fixing -> 'HF fix <sha>' -> queue. Then 'HF2 go': DECISION default sdr-gamut -> native after ports land. STALE known-red (all pass now): panel-dashboard, hdr-banner, windows, files-viewer, hdr-brightness -> remove in 1.11.
- Lead facts: avoid list_sessions (149 KB) -> get_session per id; commit lead edits at once (merge refuses a dirty tracked tree; gate runs in a scratch worktree, main may move by non-overlapping commits); never ask a worker to merge another worker branch (permission layer refuses, PFB blocked twice) -> fresh session on the wanted base; tell workers 'do not stop to ask'. B0: cold start ~232 s vs 120 target. PFB easing drop refused; tagged sRGB decode intended.
- Lead rules: merges in background with `timeout 7200000`, one journey run at a time; clone not shallow; new crates/wm files need journey-paths.toml entries on main first; strip worker attribution trailers (`--message-file`); keep this file < 12000 B or every merge lint fails (context budget); a gate failing on a Python case: run it alone on main AND on the branch before blaming load (files-viewer was a real TC regression).
- OWNER 10:10: START REFACTOR NOW, all Phase 3 stages as dependencies allow, no wait for Phase 1 re-measure (1.11-1.14 continue on main in parallel, merged into refactor). Phase 2 measure round SKIPPED entirely. S2 named deletions approved without batch (.agents plans/audits/dumps/profiles, shots/, ~50 unreferenced + competitor benches, nested backend, retired flow fixtures, dead deps); lead lists kept benches. S1 inventory: owner sees ONLY proposed deletions (one-line reason), rest kept unasked.
- OWNER 10:45: S1 deletion batch APPROVED as recommended: lock --idle flag, theme.success token, just run alias, stilra-nested pkg + scripts/dev/desktop, ui ButtonStrip/SuffixField/TimedIndicator, plus internal leftovers (unused test switches, dead fns, unreferenced examples/fixtures, orphan dev scripts/modules/recipes), each re-verified against the PI-landed tree first; in-use items stay.
- OWNER 10:55: do NOT wait for owner; finish ALL phases without guidance (lead decides every question incl. inventory deletions, conventions, visible UI merges; record each decision); merge refactor into main after all phases once the full gate is green (normal merge, no force push). Still never touch: packages, Xwayland, HDR, capture, stilra hdr, profiler (kept).
- LEAD 10:50 UI consolidation (owner delegated): plan = origin/worker/ui1-component-inventory:.agents/inventory/ui.md (copy .target/lead/inventory/ui.md), slices U1..U11 section J (order: U1 | U2 + U3 | U4 + U5 | U6, U8, U9, U10 | U7 | U11; ui crate files are the contention point, max 3 workers). Lead picks: scrim = theme.overlay_scrim (I.1); notification card look = toast leads (I.5); all other visible merges accepted with shared Modal look as default. Shots of U7 sign-in and U9 notifications go to owner as info, not for approval.

## Workers
- none

## Queued
- OWNER 12-10 19:00 FUTURE WORK, start only after the refactor is merged into main (do not start earlier):
  1. Files: phone support. Connect a phone to the computer and retrieve its files in Files; same seamless handling for other devices such as USB drives (appear, browse, copy, eject without setup).
  2. Wine: (a) tray items of Wine applications natively supported and rendered in the panel tray; (b) fix input bugs such as the BSG launcher for Escape from Tarkov: window is interactive but typing into its input field does not work. Goal: Wine applications behave seamlessly.
  3. Notifications: owner does not like the icon shown in each notification (bell tile left of every entry in the notification list); remove or redesign it.
  4. Panel tray: fix the tray layout (owner screenshot 12-10, vertical panel): icons sit in an uneven grid - Discord alone on the first row, then rows of two (network + shield, volume + bell with dot), muted mic alone, then the expand chevron; sizes and alignment look inconsistent. Owner said only "fix tray": confirm the exact fault with the owner before designing.
  5. Files image viewer (owner 12-10 19:50): (a) feels laggy, must be smoother; (b) no closing animation/transition; (c) cannot exit by clicking outside the viewer; (d) weird warp effect when switching between images.
- OWNER 12-10 19:00: handoff is not limited by size (line, byte and line-length limits removed from the budget check on main and refactor). Hook injection still shows only the first 10,000 characters; read the file for the rest.
- JS leftovers -> 1.11: profile_case.py sleep(5); vclock windows re-add; P3R panic digest lost.
- After the programme (owner perf round): C2b, M1 lazy dumb buffers, P7 C1b default on, wm startup 289/378 ms.

## Open review notes
- F2 remove_elevated parent swap race (low); verified_tool accepts root-owned sticky dirs. LGN-01: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit fb8d4be7 not independently re-reviewed.
- Real-GPU/hardware behavior is unverified throughout (owner builds only after Phase 3); state it in affected commit bodies.

## Known failures
- Full gate green on 4a127a059 (lead, 1168.8 s); vm-test REDUCED in cloud (no KVM): boot proof only.
- Unverified, owner hardware (list: docs/migration-2026-12.md section d): real GPU/KMS, KVM VM test, mpv vaapi + HDR journeys, most bench areas, churn rows 10/10 + planted leak, session in sandbox launcher, nix build of profiler package.
- Open: software-row wm PSS +50 MB vs old main (cause unconfirmed, expected lavapipe); bench-idle notification turns/s 89.6->60.3; nix VM cold build 12.4 min; tools/bench near cap 32500 (tables split out 12-10).
- 12-11: UNVERIFIED on owner hardware: udmabuf CPU fix (no /dev/udmabuf in cloud), greeter cursor (nix eval only, no VM build). Rejected: XXH3-like vectorized row hash (1.9x faster but commutative per lane: swapped 64-byte blocks collide); real XXH3 key schedule is a candidate for the non-udmabuf fallback. Candidate: resize commits (SIZE gate) still CPU-copy in shm.rs even with udmabuf.
- 12-10: notification_expiry failed once under parallel test load, passed alone and in the next gate (flaky?). bench-stress not yet run end to end (first smoke failed: stilra-profile path, fixed). Owner focus-lag fix unverified on hardware. Crash 22.51 undiagnosable (report held next session logs).
- Deviation: colour management does not raise the protocol v1 max_cll/max_fall range error (mpv compatibility).
- Lead disk: allowance ~70 GB; full runs fill it. Free .target/lead/gate-wt/.target and .target/flow first.

## Next actions
- OWNER 12-11 (latest): "Optimize autonomously without relying on me to repeatedly run profiles; when you hit a wall improve profiling/logging/stress tests; involve me only when absolutely necessary." Profile 00.20 (build 754308caa): wm still 35% CPU (kernel 20%); diff::diff 47% of sampled; only surface #112 took udmabuf; thunderbird #13 (42 MiB, 30 identical full-damage commits/s, 963 diff jobs = ~6 s/24 s) and firefox #141/#159 stayed on CPU, reason unrecorded. Landed: cachestat page check (fallocated pools no longer "holes"), unwritten refusals retried with backoff, `shm-route` trace + "Shm copy routes" report section + reason in process-cpu finding, refusal errno in wm.log. Top hypothesis untested: Gecko memfd pools lack F_SEAL_SHRINK (udmabuf EINVAL); next capture names it. KWin research (Xaver blog 2026-05-06): udmabuf needs client cooperation (page-aligned per-buffer memfds; Qt 6.11.2 changed), falls back to one blocking CPU copy; VK_EXT_external_memory_host impossible on amdgpu for fd-backed memory (rejected). Landed with it: diff hashes the pool in place (sealed via `Mapping::image`, unsealed under `FaultGuard` via new `Mapping::read_image`) with 2-row interleaved hash: 42 MiB diff median 7.2 -> 5.0 ms in cloud, process_vm_readv kernel copy gone. Truncation mid-read -> zero pages -> "unreadable shm buffer" protocol error (tested).
- OWNER 12-11: reduce CPU first; ask owner for a new profile after install to confirm udmabuf fix (expect diff::diff gone from wm sampler). Profiler improvements continue per owner ("identify root causes more easily").
- ACTIVE (owner 12-10 23:30): run `just bench-stress` (100 windows, scale 1.15), profile, optimize wm, merge each gated improvement to main; no waiting for owner tests.
- 21:20 SWITCH DONE: refactor 4a127a059 merged into main a8ec70aba (normal merge), pushed. No workers running; all sessions archived (V1 without final report).
- Owner next: hardware checks from docs/migration-2026-12.md; then the Queued future work items 1-5 (not started).
- Owner asked 21:15: workers push only their assigned branch (worker.md); lead deletes landed worker branches when archiving (lead.md). 310 branches on origin (198 worker/*, 102 claude/*, 8 proof/*, refactor): deletion offered, NOT done, waits for the owner to name the groups.
- Workflow debt: orchestrate compares worker branches with main (false "conflicts with main" alerts when the base is another branch); .target/lead/refactor-wt can be removed.
