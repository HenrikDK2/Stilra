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
- LIVE 05:18: B0 session_018eWcZ8TSJfoDs49sgqfSJ9 (told to wrap up) | FL2 session_018eWcZ7JF9JpNATN55Gvzhq (Python windows first, then webrtc-share, hdr-brightness, files-viewer) | T2 session_018eWcZ7Gs3ag85T31jVL3Uq (idle; on 'TC landed' it merges main, wires advance_clock -> 'T2b done') | port wave below.
- MERGE STATE 05:18: `.target/lead/land-wave3.sh` running (log land-wave3.log): 6 gate-failed Python cases alone x2 on stack tip ef71e92 (main+IP+TC+HC2), then IP 1df39e3, TC 1df6b8f, HC ef71e92, FK 7b82f4d, SI fabc3d0 with `--skip journey`. Reason: 3 IP gates + 3 FK gates (15-16 min each) failed only on Python load flakes that also fail without the change (files-viewer, hdr-brightness, windows fail even re-run alone). Then: message T2 'TC landed'; merge FL 3ac72c2 (63/65, carries PD; normal gate); archive IP, TC, HC, FK, SI, FL, CI-done sessions (ids: git log of this file).
- Harness facts (worker-run): tier 1 = compositor in-process (wm::testing::Control: windows, focus, animation, input, frame, idle-acked advance), apps as child processes on the frozen vclock; pilots 236-448 ms, 3x20 concurrent 60/60, planted faults caught; wm and stilra-journey have no unsafe. Tier 2 pilot (boot, files window, kill wm, restart restores) 871 ms, 20/20; test global = cfg(testing) + secret file. Security reviews TC and T2: ok. Lead approved: check-crates HARNESS dev-dep exception; RustCrypto + bignum in fakes only.
- CI inventory (.target/lead/ci-table.txt, worker/ci-case-inventory c5eb42c4): 62 cases; 8 duplicate pairs and 7 weak cases listed there; its tier column is wrong.
- LANDED today: SEL 388599a0, CS e8cb9162, BS a75a2cdb, CPU 7ed9ffff, MP 702927b5 (gate: reach-based selection, failed case re-runs alone = FLAKY, `--tag A B`, moved-main rebase; open: gate time limit, justfile selects all), path-map entries 158b77a8 + 4e7c1258.
- IP follow-ups still open: harness env isolation and shader cache (in HC brief); verify launcher/look journey build phase in a fresh session; port app clients (after HC).
- Lead rules learnt today: merges in background with `timeout 7200000`; lead clone must not be shallow (`git fetch --unshallow`); new crates/wm files need journey-paths.toml entries before the squash lints (add on main); strip worker attribution trailers with `--message-file`; CPU landed 7ed9ffff (suite vk-only except hdr-identity, hdr-parity, wallpaper; 144->76 runs; LP_NUM_THREADS=2).
- CLOSED: R0 research 46f153f (findings only); HT, FC2, BD, LK already on main (worker claims); H7 6f46da5 dropped (15 conflicts); BA audit 575afa64: only c7-notify-timer-spin 9ed6f4b0 maybe open; PD 5e1c6472 lands via FL.
- 05:17 PORT WAVE (1.10; base ef71e92; each -> '<TAG> done <sha>', table in commit body): PFA session_018eWcZ6D73CF7qL1kgRZwnF pfa-port-files-a | PFB session_018eWcZ6KoNDm5N9qV9TrkPU pfb-port-files-b | PPD session_018eWcZARfT9q4AxLRVEuTd7 ppd-port-panel-dock | PNT session_018eWcZACMWPdTvXuzhbpSAN pnt-port-notifications (+reload, wallpaper) | PWM (Opus) session_018eWcZ6XBV48ukwDo5TsLRk pwm-port-compositor | PHA (Opus) session_018eWcZ8okgtPmH1LPM9MfLg pha-port-hdr-a | PHB (Opus) session_018eWcZ7dYzHsT49Yontd9mp phb-port-hdr-b.
- Not yet assigned (tier 2, after T2b): lock, polkit, greeter-*, portal, webrtc-share, firefox, logs, profile-*.
- 05:28 STACK REGRESSION: Python files-viewer ('did not slide the images in the navigation direction', event deadline, 14.5 s) fails 2/2 alone on ef71e92 but passes 2/2 alone on main (27 s); the other 5 gate-failed cases pass 2/2 alone on the stack. Nothing of IP/TC/HC landed. Bisect running (.target/lead/bisect-fv.sh, log bisect-fv.log: IP 1df39e3, TC 1df6b8f, HC 17aac00, 2 rounds each) -> send the culprit back to its worker (IP session_018eWcZ7N748PRiDTdrQNKcR, TC session_018eWcZ6LYWmiX6pfsFvrS7h, HC session_018eWcZ8GsKWAVBrHJtEQeWY).
- 05:40 PPD done c5d8959 (worker/ppd-port-panel-dock): ported 5 (seek_folders 370 ms, seek_launch_paths 275, osd_power_menu 490, dock_peek 2340, panel_rail 257; 20/20 concurrent; planted faults caught; Python parity argued, not run); left as 'tier 2': dashboard calendar/resources/tray/sound, dock launch/drag, OSD volume etc. because the fakes were not at its base -> PPD2 after FK/SI land.
- FINDING (PPD): untrusted wm_panel_v1.Preview returns before init -> compositor panic (handlers/desktop/panel.rs:280) -> NI (Opus) session_018eWcZ7Y9JoqRyarWAiCUtr dispatched on main, worker/ni-newid-panics, fix + audit of all handlers -> 'NI done'.
- 05:50 BISECT files-viewer alone (2 rounds): main 2/2, IP 1df39e3 2/2, HC1 17aac00 (IP+HC, no TC) 2/2, TC 1df6b8f 1/2, stack ef71e92 0/2 -> TC is the culprit; sent to TC -> 'TC2 done <sha>' (cause + 10/10). HC2 and all port branches carry TC: they need TC2 merged in before landing. RUNNING .target/lead/land-wave4.sh (log land-wave4.log): IP, FK, SI with --skip journey, then FL normal gate.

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
- Lead disk: allowance ~70 GB; full at 05:35 (builds failed 'No space left', first bisect void). Freed 21 GB by deleting .target/flow/incremental and .target/lead/gate-wt/.target/flow/incremental; scratch worktrees each cost a full target dir: remove them after use, run them with CARGO_INCREMENTAL=0, check df before gates.

## Next actions
0. Read `.target/lead/land-wave2.log`; land MP, FK, IP, SI; archive their sessions; then TC, HC, T2 as they report.
1. After IP lands: dispatch IP follow-ups (a)-(e) and WPs 1.4 merge pipeline, 1.7 tier-2 control protocol, 1.8-1.10 harness + port.
2. On 'FL done'/'FL2 done': merge; on 'B0 done': read table, record numbers.
3. Watch workers each 20 min; report milestones only.
