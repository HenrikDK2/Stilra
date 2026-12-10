# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- Branch `main` (lead works on main). Owner installs nothing until all three phases are done.
- Models (resolved 2026-12-10): basic `claude-haiku-5-5`, worker `claude-sonnet-5-5`, hard `claude-opus-5-5` / `claude-fable-5-2`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script = `scripts/dev/cloud-setup`, saved by owner). Workers report "env dead" on nix 403.
- Watchdog: `scripts/dev/orchestrate run` in background while workers run; no send_later.

## Owner requests (open)
- ACTIVE PROGRAMME (approved 2026-12-10 02:00Z): `.agents/plan-refactor-2026-12-10.md` = binding owner decisions (section 2), facts, work packages. Strict order Phase 1 speed -> Phase 2 tokens -> Phase 3 refactor. Each phase gate: two-line result + next-phase question round; continue only after owner answers. New owner requests are queued unless blocking.
- Reports to owner: milestones and decisions only. Old "owner checks pending" list is dropped by the owner.
- OWNER 08:15: Phase 2 REOPENED = research-grade first-principles optimisation of the whole agent architecture, Anthropic + OpenAI (retrieval, memory, orchestration, tokens, tools, caching, provider-specific, deterministic execution; baselines; implement + benchmark; iterate; 300K stays). Effort ONLY medium (hook). No measurement-only reruns (08:02). Lead side ~1.36 B cache-read over ~12.4K calls (worker/p2-ledger 89f964b).
- OWNER 08:50 (repeat): NO handoff, rotation or compaction before 300K, lead or workers; never propose it. Docs fixed.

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
- P113 running worker/p113-flakes-gate -
- S12N running worker/s12n-share-real 877b430c owner=lead
- S12P running worker/s12p-last-python -
- S16 review worker/s16-docs 8731070d
- V1 review worker/v1-churn-textures 5b0c8898 owner=lead

## Queued
- OWNER 12-10 19:00 FUTURE WORK, start only after the refactor is merged into main (do not start earlier):
  1. Files: phone support. Connect a phone to the computer and retrieve its files in Files; same seamless handling for other devices such as USB drives (appear, browse, copy, eject without setup).
  2. Wine: (a) tray items of Wine applications natively supported and rendered in the panel tray; (b) fix input bugs such as the BSG launcher for Escape from Tarkov: window is interactive but typing into its input field does not work. Goal: Wine applications behave seamlessly.
  3. Notifications: owner does not like the icon shown in each notification (bell tile left of every entry in the notification list); remove or redesign it.
  4. Panel tray: fix the tray layout (owner screenshot 12-10, vertical panel): icons sit in an uneven grid - Discord alone on the first row, then rows of two (network + shield, volume + bell with dot), muted mic alone, then the expand chevron; sizes and alignment look inconsistent. Owner said only "fix tray": confirm the exact fault with the owner before designing.
- OWNER 12-10 19:00: handoff is not limited by size (line, byte and line-length limits removed from the budget check on main and refactor). Hook injection still shows only the first 10,000 characters; read the file for the rest.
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
- 18:25 HANDOVER. main=08331e4b7+handoff; refactor=f2150fbed (landed: all S6, S11B, S12A/B/D/E/I, S15, P112). Running workers (lead session_018eWcZ7SzVT8fcuTtC9RKHL): S12N session_018eWcZ993ogkenqMnarrvvJ worker/s12n-share-real (share-real, replaces S12K D-Bus client; relay its READY sha to S12M); S12M session_018eWcZ69KbB1LpshWCmtM3F worker/s12m-bench-union (merges S12L 5d8765cce + S12N + V1, splits bench to tools/bench, deletes last Python).
- 18:25 cont. V1 session_018eWcZ6erMLKkToVedWGxf6 worker/v1-churn-textures (verdict: not a regression; now fixing churn checks + PSS +50 MB attribution; S12M merges its tip); P113 session_018eWcZ6bp3TNDLSiH3SyDLB worker/p113-flakes-gate (flakes power_menu + mako, gate full stage, warm verdict <60 s); S16 session_018eWcZAYeQFcUvkwjWRPSGC worker/s16-docs (docs + docs/migration-2026-12.md; check its three verify-at-S17 sentences).
- 18:25 TODO in order: land P113, S16, S12M union on refactor by hand (subshell in .target/lead/refactor-wt, never cd into it: main hooks break there; squash, strip trailers, just lint + cargo check -p wm [--all-targets --features testing], push); at S12M landing apply its crate-size-caps lines, git rm libs/support/profile Python, confirm git ls-files *.py empty. Then S17: merge main into refactor, full suite + vm-test green, WP 1.14 table, then normal merge refactor->main as the LAST action of the session (hooks on main change). Owner gets commit, migration list, dropped lists, hardware checks.
- 18:25 OPEN/unverified: nix VM cold build 12.4 min; bench-idle notification turns/s 89.6->60.3; replug p50 delta (closed unresolved); owner hardware checks (real GPU/KMS, KVM VM test, dmabuf-gpu, bench capture, share-real 5120, bench-ram unmeasured rows, stilra-profile sandbox live, X11 clipboard bridge, pixel-ledger gap 1/30). Details: .target/lead/journal.md (untracked, this container only).
- 18:40 S16 docs landed on refactor (lint 0; three verify-at-S17 sentences still to check). S12N READY c3b8e06 relayed to S12M. P113 part 1 at 53adb2d (parts 2-3 running); it needs flake.nix devShell git (lead edit). OWNER 18:38: 2 percent usage left, wanted finish in 30 min: NOT possible (bench union + P113 + full suite outstanding); switch to main NOT done.
- 19:02 P113 9792ec5 removes the mako notification backend (backend.rs, notifications-mako case, backend config key now ignored, nix option, docs). Source: message typed in the P113 session from the web app at 18:56:59Z ("Remove the mako back-end, should only work with our native solution, tell lead after done that owner requested it"); lead saw it in the session record, owner has not said it to the lead. Land with P113 unless owner objects; add to migration list (config key + nix option removed). Lead edits at landing: flake.nix devShell drop mako, add git. P113 parts 2+3 code c95677c, evidence running.
- 19:20 S12M union LANDED on refactor (bench suite = tools/bench stilra-bench 32430 lines, tools/common, tools/dev 24580; caps: tools/dev line dropped, tools/bench 32500; lint 0, wm product + testing checks ok; contains S12H/J/K/L/N + V1 2f52b6397). Many bench areas UNVERIFIED in cloud (table in commit body). Left: 59 .py files (libs/support/profile 51 = lead deletes after checking importers + nix wrapper cli.py; nix/tests 2; seed-target.py; session_io.py, bench_slot.py, directory_events.py still imported by scripts/dev/session|sandbox + nix tests). Then P113 landing, V1 final report, S17.
- 19:22 S12P dispatched (Sonnet, session_018eWcZAqkJEmRrjSbDRmBhS, worker/s12p-last-python, base fc20825d5): delete libs/support/profile + nix python wrapper, port scripts/dev/session, sandbox --bench, seed-target to Rust; only nix/tests Python may remain. S12N, S12M, S16 archived. Running: P113, V1, S12P.
