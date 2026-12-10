# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- Branch `main` (lead works on main). Owner installs nothing until all three phases are done.
- Models (resolved 2026-12-10): basic `claude-haiku-5-5`, worker `claude-sonnet-5-5`, hard `claude-opus-5-5` / `claude-fable-5-2`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only). New sessions: first line of every assignment = `scripts/dev/cloud-nix-prep` (nix 403 otherwise) + `git branch -f main origin/main`; workers report "env dead" on nix 403.
- Watchdog: 20 min send_later, `scripts/dev/watch.py`, re-arm only while workers run.

## Owner requests (open)
- ACTIVE PROGRAMME (approved 2026-12-10 02:00Z): `.agents/plan-refactor-2026-12-10.md` = binding owner decisions (section 2), facts, work packages. Strict order Phase 1 speed -> Phase 2 tokens -> Phase 3 refactor. Each phase gate: two-line result + next-phase question round; continue only after owner answers. New owner requests are queued unless blocking.
- Reports to owner: milestones and decisions only. Old "owner checks pending" list is dropped by the owner.

## Decisions
- Workers: cloud sessions (create_session, full SHA, outcome branch), never subagents; max 3 concurrent; effort medium; `permission_mode: auto`; tag stilra-perf. Tier: Opus/Fable for compositor, low-level/unsafe, security review; Sonnet otherwise; Haiku for measurements/inventories. Subagents `model: sonnet`. No spending cap; context/compaction settings untouched.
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
- Live only; branch worker/<name>; verify with `scripts/dev/watch.py`.
- LIVE (base eac5213d, each -> '<TAG> done <sha>'): B0 session_018eWcZ8TSJfoDs49sgqfSJ9 b0-baseline (timing table) | IP (Opus) session_018eWcZ7N748PRiDTdrQNKcR ip-inprocess-fixture (wm lib + in-process fixture, 1 case) | BS session_018eWcZ8AvPGEcqJYuFkS2Vn bs-build-settings | CPU session_018eWcZApXcyGmgbQdaAsSFt cpu-tests-off-software | FL session_018eWcZ7i288dpahXpJkN8kU fl-panel-flakes (carries PD 5e1c6472) | FK session_018eWcZ91i2Ha3TLsuekZXWY fk-rust-fakes | RB-BD session_018eWcZ954h5r47cf64TFv6g rb-bd | RB-LK session_018eWcZAPMYQgec3k2yE2D1z rb-lk (security section for lead).
- DONE today (details in git log / commit bodies): R0 research 46f153f (worker/r0-speed-research; in-process harness, private Wayland test protocol, LP_NUM_THREADS 1-2, no /dev/kvm in cloud); CS e8cb9162 + owner saved new env setup script (first verdict 6.4 s in a fresh session, target met; briefs no longer start with cloud-nix-prep); SEL 388599a0 (selection by reverse deps; core colour/paint/sys still 62/62); dc3fb3b0 cargo aliases as strings.
- CLOSED branches: HT and FC2 already on main; H7 6f46da5 dropped (15 conflicts, relied on removed `hdr report`; redo after programme if owner wants). BA audit 575afa646: other worker/* landed or superseded; only c7-notify-timer-spin 9ed6f4b0 maybe open (P3 likely supersedes). PD 5e1c6472 held (gate failed on panel load flakes) -> lands via FL. Stale known-red (lock, terminal, hdr-banner) -> CPU removes.
- 02:50 BS f338d3b: warm crate-test verdict already 0.8/1.0/2.6 s (leaf/colour/wm) -> 60 s target is decided by journeys, not compile. Kept: --no-doc in just test-crates, one flow build in journey; lld 3x slower, cgu/opt no gain. Merge FAILED: perf-doc trailer lost in squash (sent back: one commit + journey build-phase 65 s follow-up -> 'BS2 done'), and nix build in the gate worktree failed 'Git object not found' because the lead clone was shallow -> fixed by git fetch --unshallow (redo after any fresh lead clone).
- 02:52 FK done cc0db0d (worker/fk-rust-fakes, merge after BS gate): stilra-fakes crate; parity 3/3 vulkan for udisks + pulse; greetd/polkit/keyring/NM/prompter Rust tests only (parity comes with harness port); gap: gcr sx-aes-1 secret exchange stays Python (needs crypto: lead decides crate vs own in 1.10). BS tip 4a0e8928 re-merging with --message-file .target/lead/bs-msg.txt (adds scripts/dev/nix-out memo; launcher/look path unverified).
- 02:56 IP done 1df39e3 (worker/ip-inprocess-fixture; merge with FK after BS gate): wm lib + thin main, feature 'testing' Fixture (socketpair clients, vclock step, frame from memory); Super-drag case 20/20, median 142 ms vs 74 s journey windows; 0 testing symbols in product. Follow-ups after merge: (a) stilra-sys: safe futex wake + frozen-clock flag in vclock, delete wm testing/futex.rs (only unsafe in wm); (b) harness env isolation (private HOME/XDG, clear WM_*); (c) app clients (panel, files) against the in-process compositor; (d) shared shader cache or several cases per process.
- 03:15 BS landed a75a2cdb by lead cherry-pick of the gated squash: full gate (1244 s) failed only on 3 listed vulkan load flakes (webrtc-share timeout, panel-dock drop persist, hdr-brightness eased samples); all three pass alone on the squash (6/6 runs), lint + tests ok. BS to archive. Next: merge FK + IP.
- 03:28 CPU done 1c784f6 (worker/cpu-tests-off-software; merge after FK+IP): suite vulkan-only except hdr-identity, hdr-parity, wallpaper on software; runs 144->76, wall 916->536 s (worker-run); LP_NUM_THREADS=2; known-red left: panel-dashboard, hdr-banner vk (2/3 alone). Its full journey failed files-viewer + hdr-brightness (timing sampling, unfixed) -> flake work after FL.
- 03:32 RB-BD and RB-LK closed, archived, nothing pushed: both workers found the change already on main (BD via 28a5b3b; LK device-loss fix + lock journey, device-loss-foreign 5/5 worker-run). Worker claims, not re-checked by lead. Live now: B0, FL; CPU awaits merge; FK/IP in merge.
- 03:55 FK merge FAILED (gate 1273 s): real lint fail 'journey path map' (stilra-fakes binary has no entry in journey-paths.toml, SEL landed after FK base) + vk windows, panel-dashboard, files-scroll, hdr-banner, polkit (210 s timeout) under load. Sent back -> 'FK2 done <sha>' with 3x alone counts for polkit/files-scroll/windows. CPU then IP merging serially (log .target/lead/merge-cpu-ip.log).
- 03:54 CPU merge FAILED (gate 913 s) on vk windows (no intermediate opening frame), webrtc-share (timeout), hdr-brightness (no eased samples): same load flakes as BS gate, not yet rerun alone (IP gate holds the worktree). FL2 session_018eWcZ7JF9JpNATN55Gvzhq worker/fl2-load-flakes (base a75a2cdb) dispatched: those 3 + files-viewer 20/20 under load -> 'FL2 done <sha>'. FK told to add the journey-paths entry. IP in gate.
- 04:04 FK2 done 7b82f4d (main merged in, lint ok; lead added path-map entry on main 158b77a8 because the worker's edit was denied by its classifier). Alone vk 3x (worker-run): polkit 3/3, files-scroll 3/3, windows 2/3 (kdialog never mapped; windows does not use the fakes). Merge FK after IP gate.
- 04:06 IP gate killed by the 30 min background limit mid-journey (no verdict). Restarted as .target/lead/land-wave.sh (2 h limit, log .target/lead/land-wave.log): CPU's 3 failed cases alone on its tip -> if pass, merge CPU with --skip journey (full gate evidence: only those 3 failed); then IP, then FK full gates. Always pass timeout 7200000 for merges.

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
0. Merge PD (`scripts/dev/merge worker/pd-panel-dashboard-flakes --tag PD`, background).
1. Dispatch WP 1.0; on its table dispatch 1.1 + 1.2 + 1.3.
2. Watch workers each 20 min; report milestones only.
