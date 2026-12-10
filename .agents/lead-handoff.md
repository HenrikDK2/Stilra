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

## Decisions
- Workers: cloud sessions (create_session, full SHA, outcome branch), never subagents; effort medium; `permission_mode: auto`; tag stilra-perf. Tier: Opus/Fable for compositor, low-level/unsafe, security review; Sonnet otherwise; Haiku for measurements/inventories. Subagents `model: sonnet`. No spending cap; context/compaction settings untouched.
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
- OWNER 02:30: worker cap lifted ('allowed to use more workers'); lead sizes waves by path overlap only.

## Workers
- Live only; branch worker/<name>; verify with `scripts/dev/watch.py`. Briefs need the lead.md YAML keys (hook checks `acceptance:`), full SHA, no shared-rule repeats.
- OWNER 04:19: 'Speed this up' + 'Always use as many agents as you want'.
- LIVE 04:56: B0 session_018eWcZ8TSJfoDs49sgqfSJ9 (told to wrap up) | FL session_018eWcZ7i288dpahXpJkN8kU (panel flakes, carries PD; status asked) | FL2 session_018eWcZ7JF9JpNATN55Gvzhq (webrtc-share, hdr-brightness, windows, files-viewer under load) | HC (Opus) session_018eWcZ8GsKWAVBrHJtEQeWY hc-harness-core (tier 1 crate libs/support/journey + 3 pilots) | CI (Haiku) session_018eWcZAksrjnvomEbe6P6SQ ci-case-inventory.
- LANDED today: SEL 388599a0, CS e8cb9162, BS a75a2cdb, CPU 7ed9ffff, MP 702927b5 (gate: reach-based selection, failed case re-runs alone = FLAKY, `--tag A B`, moved-main rebase; open: gate time limit, justfile selects all), path-map entries 158b77a8 + 4e7c1258.
- MERGE QUEUE (land-wave2.sh running: FK, IP, SI; then TC, then T2b; sessions idle, archive after landing): FK session_018eWcZ91i2Ha3TLsuekZXWY 7b82f4d | IP session_018eWcZ7N748PRiDTdrQNKcR 1df39e3 | SI session_018eWcZAmGgAXnCApwFtozX4 fabc3d0 (on FK; X11 clients, sx-aes-1, portal caller; full-suite-only: kdialog, Firefox, Chromium, GTK, foot) | TC session_018eWcZ6LYWmiX6pfsFvrS7h 1df6b8f (on IP; security review ok) | T2 session_018eWcZ7Gs3ag85T31jVL3Uq 30be14c (on FK; security review ok; after TC lands message 'TC landed' -> it merges main, wires advance_clock -> 'T2b done').
- MP session_018eWcZ793FUzipn91fX9guc: archive.
- Facts: TC trait wm::testing::Control, queries < 1 us, frame() 8.1 ms, 4 cases 20/20 in 0.6 s, wm unsafe=0. T2 pilot (boot, files window, kill wm, restart restores) 20/20 mean 871 ms; global needs cfg(testing) + secret file; nested bwrap fails inside scripts/dev/sandbox. IP Super-drag 142 ms vs 74 s journey. FK parity only udisks + pulse. All worker-run.
- IP follow-ups still open: harness env isolation and shader cache (in HC brief); verify launcher/look journey build phase in a fresh session; port app clients (after HC).
- Lead rules learnt today: merges in background with `timeout 7200000`; lead clone must not be shallow (`git fetch --unshallow`); new crates/wm files need journey-paths.toml entries before the squash lints (add on main); strip worker attribution trailers with `--message-file`; CPU landed 7ed9ffff (suite vk-only except hdr-identity, hdr-parity, wallpaper; 144->76 runs; LP_NUM_THREADS=2).
- CLOSED: R0 research 46f153f (findings only); HT, FC2, BD, LK already on main (worker claims); H7 6f46da5 dropped (15 conflicts); BA audit 575afa64: only c7-notify-timer-spin 9ed6f4b0 maybe open; PD 5e1c6472 lands via FL.
- 05:01 FL partial 3ac72c2 (worker/fl-panel-flakes, carries PD; queue merge after TC): calendar reverse-click fixed (panel honours STILRA_MOTION_SPEED, journey 0.25x); loaded vk panel-dashboard+panel-dock 14/20 -> 63/65 (worker-run). Residual 1/25-1/40: CPU/RAM reading, portal startup timeout sharing.py:147, Firefox drop 4 s deadline -> left to gate re-run + harness port. Check at merge: STILRA_MOTION_SPEED must not be a release-build test switch.
- 05:03 HC done 68d92e6 (worker/hc-harness-core, on IP): tier-1 harness stilra-journey; compositor in-process, apps as child processes on a socketpair sharing the vclock (in-process apps blocked: bin-only crates, own loops, globals); pilots 20/20 mean ms: seek_placement 274, grid_names 257, move_trails 404; 3x20 concurrent 60/60; each catches a planted fault its Python original catches (worker-run). Lead: HARNESS dev-dep exception in check-crates approved.
- HC2 sent: merge main + TC, use TC Control/advance, poll -> stilra-sys, porting guide -> 'HC2 done'. Merge order: IP, TC, HC2, T2b; FK with --skip journey (windows flake), SI, FL.
- 05:10 CI done c5eb42c4 (worker/ci-case-inventory, commit body = table; copy .target/lead/ci-table.txt), archived: 62 cases; areas: capture-hdr-colour 15, files-dock-panel 14, visual-polish 13, compositor-input-drag 5, lock-greeter-polkit 4, crash/device-loss 3, unclear 8 (profile-*, portal, reload, notification-duplicate, logs); 22 cases with ~76 sleeps. Its tier column is wrong (calls everything tier 2; HC pilots show launcher/files/window cases run tier 1): lead assigns tiers in port briefs.
- 05:15 HC2 done ef71e92 (main + IP + TC + HC; Control-based waits, no unsafe, porting guide libs/support/journey/src/porting.rs; 3x20 60/60). IP gate #3 FAILED (976 s) on files-viewer + hdr-brightness even re-run alone; both also fail on branches without IP -> serial gates stopped. RUNNING .target/lead/land-wave3.sh: 6 gate-failed cases alone x2 on the stack tip ef71e92, then IP, TC, HC, FK, SI with --skip journey (log land-wave3.log).
- 05:17 PORT WAVE (1.10; base ef71e92; each -> '<TAG> done <sha>', table in commit body): PFA session_018eWcZ6D73CF7qL1kgRZwnF pfa-port-files-a | PFB session_018eWcZ6KoNDm5N9qV9TrkPU pfb-port-files-b | PPD session_018eWcZARfT9q4AxLRVEuTd7 ppd-port-panel-dock | PNT session_018eWcZACMWPdTvXuzhbpSAN pnt-port-notifications (+reload, wallpaper) | PWM (Opus) session_018eWcZ6XBV48ukwDo5TsLRk pwm-port-compositor | PHA (Opus) session_018eWcZ8okgtPmH1LPM9MfLg pha-port-hdr-a | PHB (Opus) session_018eWcZ7dYzHsT49Yontd9mp phb-port-hdr-b.
- Not yet assigned (tier 2, after T2b): lock, polkit, greeter-*, portal, webrtc-share, firefox, logs, profile-*.

## Queued
- Phase 1 waves: 1.0 baseline+research | 1.1 build + 1.2 selection + 1.3 cold start | 1.5 open branches + 1.6 tests off CPU path, then 1.7 control channel + 1.4 merge pipeline | 1.8 harness core/pilot + 1.9 fakes | 1.10 port (3 areas) + 1.11 red/flaky | 1.12 fit 8 min, 1.13 policy, 1.14 re-measure.
- 1.5 open branches (land after rebase+gate or drop): bd-bookmarks-dnd 864e5945, fc2-files-caption, ht-hdr-tools 97ea370, NT c386856, lk-lock-idle 2764d76 (security review), H7 6f46da5, pd 5e1c6472, dp-dock-peek 5b5538e, np-nix-prep-fast deef3ad, tk-token-usage 30bcf34b (Phase 2 input). Then delete all `worker/*`.
- JS leftovers -> 1.11: profile_case.py sleep(5); vclock windows re-add; P3R panic digest lost.
- After the programme (owner perf round): C2b, M1 lazy dumb buffers, P7 C1b default on, wm startup 289/378 ms.

## Open review notes
- F2 remove_elevated parent swap race (low); verified_tool accepts root-owned sticky dirs. LGN-01: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit fb8d4be7 not independently re-reviewed.
- Real-GPU/hardware behavior is unverified throughout (owner builds only after Phase 3); state it in affected commit bodies.

## Known failures
- Base-red in cloud: lock journeys (both renderers); sw files-ops, sw panel-dock per JS (unverified on lead checkout).
- Load flakes: webrtc-share sw portal_button cancellation; panel-dashboard vk scroll-settle/calendar reveal; launcher sw; panel-dock gap frames; windows x11_activation; files-ops pin_by_drag under 4 parallel journeys; vk polkit once; hdr-parity sw 3/60; vk windows/files-viewer/hdr-brightness pass on rerun. Run flaky journeys alone before blaming a merge.
- `gate --changed` may not finish in the sandbox: workers run targeted gates; lead re-runs at merge. scripts/profile/evaluate.py 2 fails.

## Next actions
0. Read `.target/lead/land-wave2.log`; land MP, FK, IP, SI; archive their sessions; then TC, HC, T2 as they report.
1. After IP lands: dispatch IP follow-ups (a)-(e) and WPs 1.4 merge pipeline, 1.7 tier-2 control protocol, 1.8-1.10 harness + port.
2. On 'FL done'/'FL2 done': merge; on 'B0 done': read table, record numbers.
3. Watch workers each 20 min; report milestones only.
