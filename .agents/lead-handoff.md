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
- Lead rules: merges in background with `timeout 7200000`, one journey run at a time; clone not shallow; new crates/wm files need journey-paths.toml entries on main first; strip worker attribution trailers (`--message-file`); keep this file < 12000 B or every merge lint fails (context budget); a gate failing on a Python case: run it alone on main AND on the branch before blaming load (files-viewer was a real TC regression).
- LANDED 05:58: FK 486f2cd3 (subject is a merge-commit line; left), IP bd42ea58, known-red e7828c0b (Python windows, files-viewer, hdr-brightness tolerated until ports land; expires 12-16), path map 50a72d0b. Sessions IP, FK archived.
- 06:00 QUEUE .target/lead/land-wave5.sh then land-wave6.sh (logs beside): NI bb49cc7 (2 client-reachable compositor panics fixed: untrusted wm_panel_v1.preview, refused 2nd input-method popup/grab) normal gate; SI cfff741 --skip journey; FL 3ac72c2 (fl-msg.txt); HC ef71e92 = TC 1df6b8f + HC2 as one squash (hc-msg.txt).
- TC2 verdict: files-viewer is NOT a TC regression: Python case race at 2 lavapipe threads since CPU 7ed9ffff (main 4/5, TC 3/5, TC at 4 threads 5/5); replaced by the Rust port. TC told to stop.
- LIVE 06:01: B0 session_018eWcZ8TSJfoDs49sgqfSJ9 (writing summary) | FL2 session_018eWcZ7JF9JpNATN55Gvzhq (told: push notes, 'FL2 done', stop) | T2 session_018eWcZ7Gs3ag85T31jVL3Uq (told: merge hc-harness-core + main, wire advance_clock -> 'T2b done')
- PI (Opus) session_018eWcZAjsavJQSontj3WQrs worker/pi-port-integrate: merges main, SI, PFA, PFB, PNT, PPD now -> 'PI ready <sha>'; lead messages it when PWM, PHA (then PHB f178a55, dedupe HDR helpers), PPD2 are done -> 'PI <TAG> merged'. Lead lands PI as ONE squash.
- PORT (base ef71e92; reports in tip commit bodies): PFA a309cfab done 13 tests (file-chooser tier 2) session_018eWcZ6D73CF7qL1kgRZwnF | PFB 5851badb done 3 (appimage-icons, archives, removable, wl-paste tier 2; compress easing half not ported: frozen clock shows no mid frames -> lead decides drop or animation-step support) session_018eWcZ6KoNDm5N9qV9TrkPU
- PORT cont.: PNT c142783c done 7 (mako, reload tier 2; CHANGES PRODUCT notification crates Instant::now -> stilra_sys::time::instant + sys timer.rs: lead review before landing) session_018eWcZACMWPdTvXuzhbpSAN | PPD c5d8959 done 5, PPD2 running (rest with fakes) session_018eWcZARfT9q4AxLRVEuTd7
- PORT cont.: PWM running session_018eWcZ6XBV48ukwDo5TsLRk | PHA running session_018eWcZ8okgtPmH1LPM9MfLg | PHB f178a55 done 5, stopped session_018eWcZ7dYzHsT49Yontd9mp.
- Tier 2 not yet assigned (after T2b): lock, polkit, greeter-*, portal, webrtc-share, firefox, logs, profile-*, mako, reload, file-chooser, appimage-icons, files-ops archives/removable/wl-paste.
- Harness facts (worker-run): tier 1 = compositor in-process (wm::testing::Control: windows, focus, animation, input, frame, idle-acked advance), apps as child processes on the frozen vclock; pilots 236-448 ms, 3x20 concurrent 60/60, planted faults caught; wm and stilra-journey have no unsafe. Tier 2 pilot (boot, files window, kill wm, restart restores) 871 ms, 20/20; test global = cfg(testing) + secret file. Security reviews TC and T2: ok. Lead approved: check-crates HARNESS dev-dep exception; RustCrypto + bignum in fakes only.
- CI inventory (.target/lead/ci-table.txt, worker/ci-case-inventory c5eb42c4): 62 cases; 8 duplicate pairs and 7 weak cases listed there; its tier column is wrong.
- LANDED today: SEL 388599a0, CS e8cb9162, BS a75a2cdb, CPU 7ed9ffff, MP 702927b5 (gate: reach-based selection, failed case re-runs alone = FLAKY, `--tag A B`, moved-main rebase; open: gate time limit, justfile selects all), path-map entries 158b77a8 + 4e7c1258.
- CLOSED: R0 research 46f153f (findings only); HT, FC2, BD, LK already on main (worker claims); H7 6f46da5 dropped (15 conflicts); BA audit 575afa64: only c7-notify-timer-spin 9ed6f4b0 maybe open; PD 5e1c6472 lands via FL.
- NI MERGED 22eed831 (NI: initialise refused new_id objects instead of panicking the composi); gate ok; known-red: hdr-brightness/vk
- SI MERGED 6c9ddaed (Merge remote-tracking branch 'origin/main' into worker/si-standins); gate ok
- FL MERGED efa23e6e (panel: honor motion speed in card reveal; journey slows calendar rever); gate ok; known-red: windows/vk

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
