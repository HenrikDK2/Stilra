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
- OWNER 04:19 'as many agents as you want' | 06:12 'full permission to do what you recommend, do not wait for my approval' (lead acts on own recommendations incl. phase gates, records decisions) | 06:25 'do not report until Phase 1 is done'.
- OWNER 06:33 design requests -> CD (Opus) session_018eWcZ9L1rEco7pN7e1fevb worker/cd-consent-dialogs: (a) 3 portal permission dialogs frosted, minimal, aligned; (b) remove compact panel sound card, icon opens the full menu. On 'CD done': lead renders before/after shots, sends in chat; PPD panel_sound Rust case then needs update.
- LANDED 06:40: FK 486f2cd3, IP bd42ea58, NI 22eed831 (first green full gate 1267 s), SI 6c9ddaed, FL efa23e6e (616 s); known-red e7828c0b (windows, files-viewer, hdr-brightness; expires 12-16). Archived: IP FK NI SI FL B0 FL2.
- QUEUE: land-wave7.sh (FL2 6df666a: overview fade + SDR white ease honour animations.speed) then land-wave9.sh (HF 665a79b night-light parser fix). Logs .target/lead/land-wave*.log. Never start a merge script while another runs (pgrep guard on the previous script name).
- PLAN: HC cannot land alone (conflicts with squashed IP). PI (Opus) session_018eWcZAjsavJQSontj3WQrs worker/pi-port-integrate is the SINGLE landing of TC+HC+T2b+all ports: 04dc55a = main+SI+PFA+PFB+PNT+PPD+PWM+PHA+PHB, 95 Rust cases x20 at 4 threads in 206 s, 1899/1900. Told to merge main, t2-boot-harness feeb268, PWM 39f4934; later tips by message. Land with --message-file (no trailers, Perf-doc line), path map entries exist for libs/support/journey and journey-boot.
- SECOND PASSES running: PFA2 session_018eWcZ6D73CF7qL1kgRZwnF (acked clock step; viewer_slide, scroll_burst 100/100 under load) | PFB2 session_018eWcZ6KoNDm5N9qV9TrkPU (compress easing via clock stepping, files-ops browse/inspect) | PPD2 session_018eWcZARfT9q4AxLRVEuTd7 (87c39e4 partial; tray, panel notifications, OSD volume, dock launch/drag on PI base) | PWM2 session_018eWcZ6XBV48ukwDo5TsLRk (overview deadlock on lavapipe: root cause, product reachable?; rest of windows; Xwayland in-process?). Each '<TAG>2 done <sha>' -> tell PI to merge.
- TIER-2 WAVE 06:13 (base feeb268; each '<TAG> done' -> tell PI): TA (Opus) session_018eWcZ7cxmWWxUMopG6mnts lock, polkit, greeter | TB (Opus) session_018eWcZ92uhkR6jhz2tWQVZf portal, file-chooser, webrtc-share, firefox | TC3 session_018eWcZ8VGwW4xoRYHuoXDWe logs, profile-*, reload, mako | TD session_018eWcZ8wNLHepkEgDAKCqQt terminal, appimage-icons, dmabuf-rgba, files-ops real-tool halves.
- OTHER: GB session_018eWcZ7BNPm87ARPD6c4oQq worker/gb-gate-bugs (journeys on all 4 CPUs, test-crates --changed fixes) | HF (Opus) session_018eWcZ7rdo2uL4zN116dLES idle until 'HF2 go <sha>': DECISION default sdr-gamut -> native after ports land. Idle, archive after PI lands: PNT PHA PHB TC HC T2.
- B0 e3347db: full gate 966-1095 s, all journeys, on 2 of 4 CPUs, cases wait-bound; cold start ~232 s vs 120 (setup prebuild covers 3 bins only); cold nix store 1200 s; scratch worktree under the repo breaks cargo aliases; 359 leaked /tmp/nix-shell dirs.
- Lead decisions 06:00-06:30: TC cleared (files-viewer = Python race at 2 lavapipe threads); PHA drops approved (hdr-metadata, hdr-banner, one parity step: duplicates); PFB easing drop refused; PNT product edits ok (instant() == Instant::now without virtual-time); tagged sRGB decode intended (KWin same).
- NEXT: (1) on each done message tell PI; when all second passes + tier-2 wave are in and PI is 20/20: land PI, archive workers; (2) HF2 go; land GB, CD; (3) WP 1.11-1.14: known-red empty, delete Python suite + worker/* branches, fit full suite in 8 min, test policy, re-measure; (4) Phase 1 gate: two-line result to owner, then continue with Phase 2 on own recommendation; (5) watchdog every 20 min.
- CI inventory .target/lead/ci-table.txt (62 cases). CLOSED: R0, HT, FC2, BD, LK, H7, BA (only c7-notify-timer-spin 9ed6f4b0 maybe open).
- Lead rules: merges in background with `timeout 7200000`, one journey run at a time; clone not shallow; new crates/wm files need journey-paths.toml entries on main first; strip worker attribution trailers (`--message-file`); keep this file < 12000 B or every merge lint fails (context budget); a gate failing on a Python case: run it alone on main AND on the branch before blaming load (files-viewer was a real TC regression).
- LANDED today: SEL 388599a0, CS e8cb9162, BS a75a2cdb, CPU 7ed9ffff, MP 702927b5 (gate: reach-based selection, failed case re-runs alone = FLAKY, `--tag A B`, moved-main rebase; open: gate time limit, justfile selects all), path-map entries 158b77a8 + 4e7c1258.
- FL2 MERGED caa0b1b6 (journey: stretch animations by config speed in load-flaky cases; overv); gate ok; flaky (passed alone): files-compress, polkit
- P20 MERGED 63718db8 (P20b: token-usage.md compaction line: 300K owner-set, not to be lowere); gate ok

## Queued
- Phase 1 waves: 1.0 baseline+research | 1.1 build + 1.2 selection + 1.3 cold start | 1.5 open branches + 1.6 tests off CPU path, then 1.7 control channel + 1.4 merge pipeline | 1.8 harness core/pilot + 1.9 fakes | 1.10 port (3 areas) + 1.11 red/flaky | 1.12 fit 8 min, 1.13 policy, 1.14 re-measure.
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
