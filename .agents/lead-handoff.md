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
- LIVE: B0 session_018eWcZ8TSJfoDs49sgqfSJ9 b0-baseline (timing table, base 31ae72a1) | FL session_018eWcZ7i288dpahXpJkN8kU fl-panel-flakes (panel-dashboard/panel-dock 20/20 under load; carries PD 5e1c6472) | FL2 session_018eWcZ7JF9JpNATN55Gvzhq fl2-load-flakes (base a75a2cdb: webrtc-share, hdr-brightness, windows, files-viewer 20/20 under load). Each -> '<TAG> done <sha>'.
- AWAITING MERGE (sessions idle, archive after landing): CPU session_018eWcZApXcyGmgbQdaAsSFt 1c784f6 | IP (Opus) session_018eWcZ7N748PRiDTdrQNKcR 1df39e3 | FK session_018eWcZ91i2Ha3TLsuekZXWY 7b82f4d.
- LANDED today: SEL 388599a0, CS e8cb9162 (owner saved env setup script; first verdict 6.4 s in a fresh session; briefs no longer start with cloud-nix-prep), dc3fb3b0 cargo aliases as strings (must stay strings), BS a75a2cdb (lead cherry-pick of gated squash; gate failed only on 3 vk load flakes, 6/6 alone), 158b77a8 path-map entry for stilra-fakes.
- CLOSED: R0 research 46f153f (findings only); HT, FC2, BD, LK already on main (worker claims); H7 6f46da5 dropped (15 conflicts); BA audit 575afa64: only c7-notify-timer-spin 9ed6f4b0 maybe open; PD 5e1c6472 lands via FL.
- BS facts: warm crate-test verdict 0.8/1.0/2.6 s (leaf/colour/wm) -> 60 s target is decided by journeys. lld 3x slower, cgu/opt no gain. Lead clone must not be shallow (`git fetch --unshallow` after a fresh clone, else nix build fails in the gate worktree).
- FK facts: stilra-fakes crate; parity 3/3 vk for udisks + pulse only; others Rust tests only; gcr sx-aes-1 exchange stays Python (crypto: crate vs own, lead decides in 1.10). FK2 alone vk 3x (worker-run): polkit 3/3, files-scroll 3/3, windows 2/3 (kdialog never mapped).
- IP facts: wm lib + thin main, feature 'testing' Fixture; Super-drag 20/20, median 142 ms vs 74 s journey; 0 testing symbols in product. Follow-ups after merge: (a) stilra-sys safe futex wake + frozen-clock flag in vclock, delete wm testing/futex.rs (Opus); (b) harness env isolation (private HOME/XDG, clear WM_*); (c) app clients (panel, files) in-process; (d) shared shader cache or several cases per process; (e) verify launcher/look journey build phase in a fresh session.
- CPU facts (worker-run): suite vk-only except hdr-identity, hdr-parity, wallpaper on software; runs 144->76, wall 916->536 s; LP_NUM_THREADS=2; known-red left: panel-dashboard, hdr-banner vk (2/3 alone).
- MERGE STATE 04:06: full gates take 15-21 min and fail every time on vk load flakes (webrtc-share, hdr-brightness 3 of 3 gates; windows 2 of 3; also panel-dock, panel-dashboard, files-scroll, hdr-banner, polkit once). FK gate #1 failed (lint path map, fixed), CPU gate #1 failed (3 flakes), IP gate #1 killed by the 30 min background limit.
- RUNNING: `.target/lead/land-wave.sh` (2 h limit, log `.target/lead/land-wave.log`): CPU's 3 cases alone on its tip -> if pass merge CPU `--skip journey`; then IP, then FK full gates. Merges: always `timeout 7200000`, one branch per call (`--tag` takes one value). A failed gate with only listed flakes: rerun those alone on the squash in `.target/lead/gate-wt`, then cherry-pick + lint + push.
- CPU MERGED 7ed9ffff (journey: run each case once on Vulkan; small software set; LP_NUM_THRE); gate ok
- 04:14 CPU landed 7ed9ffff: its 3 gate-failed cases (windows, webrtc-share, hdr-brightness) pass alone on its tip (4 runs, 92 s), then merge with --skip journey (lint + tests ok). Session archived. IP gate running, FK next.
- 04:19 OWNER: 'Speed this up' + 'Always use as many agents as you want'. Wave dispatched (each -> '<TAG> done <sha>'): MP session_018eWcZ793FUzipn91fX9guc mp-merge-pipeline (1.4; base e402ab53) | TC (Opus) session_018eWcZ6LYWmiX6pfsFvrS7h tc-test-control (1.7 tier 1 + futex/vclock; base IP 1df39e33) | HC (Opus) session_018eWcZ8GsKWAVBrHJtEQeWY hc-harness-core (1.8 tier 1, crate libs/support/journey, 3 pilots; base IP).
- 04:19 wave cont.: T2 (Opus) session_018eWcZ7Gs3ag85T31jVL3Uq t2-boot-harness (tier 2, crate libs/support/journey-boot, gated Wayland test global; base FK 7b82f4d0; needs lead security review) | SI session_018eWcZAmGgAXnCApwFtozX4 si-standins (1.9 rest; base FK; lead decision: RustCrypto crates + bignum for sx-aes-1, test fake only) | CI (Haiku) session_018eWcZAksrjnvomEbe6P6SQ ci-case-inventory (1.10 table, read-only).
- 04:38 SI done fabc3d0 (worker/si-standins, on FK; merge after FK): 4 X11 clients, sx-aes-1, portal chooser caller, wl-window ported; full-suite-only: kdialog, Firefox, Chromium dmabuf, GTK dark/text, foot pty; X11 parity 3/3 vk (worker-run). IP gate FAILED 04:35 (920 s): lint path map (new wm files untagged; fix parked in .target/lead/wm-tags.patch, apply after FK gate) + vk windows, webrtc-share, files-viewer, terminal, files-compress -> rerun alone in .target/lead/ip-wt before landing. TC interface stable 85ff922 (trait wm::testing::Control), sent to HC + T2.
- 04:39 MP done 11b09e9 (worker/mp-merge-pipeline; merge right after FK gate, before IP): docs-only gate 16.8 s, tooling 17.5 s, one crate 74 s, 1-case journey touch 131 s (worker-run); flaky-alone rerun, tags, moved-main rebase, selection fixed; NOT done: gate time limit, justfile still selects all.
- 04:42 FK gate #2 FAILED (987 s) on 6 vk load cases (windows, files-viewer, files-compress, files-scroll, hdr-brightness, polkit timeout); FK changes no journey or product file. 4e7c1258 wm path-map tags on main (IP lint fix). RUNNING .target/lead/land-wave2.sh (log land-wave2.log): MP (message file, strips worker trailer) -> then FK, IP, SI with the new gate (flaky re-run alone). Supersedes land-wave.sh.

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
0. Read `.target/lead/land-wave.log`; land CPU, IP, FK (rerun listed flakes alone if a gate fails only on them); archive their sessions.
1. After IP lands: dispatch IP follow-ups (a)-(e) and WPs 1.4 merge pipeline, 1.7 tier-2 control protocol, 1.8-1.10 harness + port.
2. On 'FL done'/'FL2 done': merge; on 'B0 done': read table, record numbers.
3. Watch workers each 20 min; report milestones only.
