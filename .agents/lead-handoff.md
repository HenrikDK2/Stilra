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
- 02:05 none live. PD archived: 5e1c6472 on origin worker/pd-panel-dashboard-flakes (journey-only: tray register awaits watcher owner, loaded 0/20 fail) NOT merged yet. PD not done: Super+s ~1/10 under load (Dashboard opens, set_drawer(None) 20 us later via keyboard_leave->lose_keyboard, input.rs:75, rail.rs:176, unverified); calendar reverse-click timing flake -> WP 1.11.
- 02:05 Phase 1 started. B0 session_018eWcZ8TSJfoDs49sgqfSJ9 (worker/b0-baseline, Sonnet): WP 1.0 timing table, read-only -> 'B0 done <sha>'. R0 session_018eWcZ8zWbXaL8GFCW3KWHH (worker/r0-speed-research, Sonnet): research for 1.1/1.7/1.8 (compile time, headless compositor testing, lavapipe, sandbox cost) -> 'R0 done <sha>'. Base 31ae72a1. PD merge call was refused by the permission classifier once; owner informed, retry only on owner word.
- 02:14 R0 done 46f153f (archived; report = commit body on worker/r0-speed-research). Per-case cost is boot+polling, not sandbox (bwrap 6 ms, dbus-daemon 10 ms). niri runs compositor + test clients in ONE process (ms per case); wlserver has insert_client but wm is bin-only -> OWNER DECISION before 1.8: in-process tier for most cases + small out-of-process tier (differs from ruling "fresh sandbox + compositor per case").
- R0 for 1.1/1.7: control channel = private Wayland protocol; fix clone mtimes + seed .target; `check --tests` verdict; linker A/B; doctests at merge; LP_NUM_THREADS 1-2. No /dev/kvm in cloud (VM tests under TCG). dc3fb3b0: cargo aliases as strings (nested gate worktree concatenated arrays; PD merge failed on it); PD merge re-running.
- 02:27 PD merge gate FAILED twice: 1st tooling (fixed dc3fb3b0), 2nd on listed load flakes, not the tray path: panel-dashboard sw cursor-shape assertion, panel-dashboard vk (known-red), panel-dock vk gap frames. Held, not landed; stays in 1.5/1.11. Gate also reports STALE known-red (pass now): lock sw+vk, terminal sw+vk, hdr-banner sw+vk -> remove in 1.11.
- 02:31 LIVE base eac5213d, all -> '<TAG> done <sha>': B0 session_018eWcZ8TSJfoDs49sgqfSJ9 b0-baseline | IP (Opus) session_018eWcZ7N748PRiDTdrQNKcR ip-inprocess-fixture: wm lib + in-process fixture, 1 case | BS session_018eWcZ8AvPGEcqJYuFkS2Vn bs-build-settings | SEL session_018eWcZ8LjjhPuG9T2jd5Dnv sel-selection | CS session_018eWcZ7Az5JTQEuR2Y8piDA cs-cold-start | CPU session_018eWcZApXcyGmgbQdaAsSFt cpu-tests-off-software | FL session_018eWcZ7i288dpahXpJkN8kU fl-panel-flakes (carries PD 5e1c6472)
- 02:31 LIVE cont.: FK session_018eWcZ91i2Ha3TLsuekZXWY fk-rust-fakes (new crate libs/support/fakes) | RB-BD session_018eWcZ954h5r47cf64TFv6g rb-bd | RB-FC2 session_018eWcZAMj59r39aXJyGC6ME rb-fc2 | RB-HT session_018eWcZ8bYE96VxZV4vpCegh rb-ht (+H7 verdict) | RB-LK session_018eWcZAPMYQgec3k2yE2D1z rb-lk (security section for lead) | BA (Haiku) session_018eWcZ7t85vUjVzjHJBCjz7 ba-branch-audit (read-only: which worker/* are landed). Merge order hint: FL and CPU first (unblock gate), then SEL/BS/CS, then RB-*.
- 02:31 RB-HT done, archived: HT removal already on main (f01d046), nothing to land. H7 6f46da5 (content-adaptive HDR metadata, 23 files +576): 15 conflicts vs main, assertions rely on removed 'hdr report' -> DROPPED per owner rule (land what passes after rebase, drop the rest); redo from scratch after the programme if owner wants it (queued).
- 02:33 RB-FC2 done, archived: FC2 already on main (d5b5ea1c4, clip fix present; files-grid-clip passes); nothing to land.
- 02:35 BA done 575afa646 (archived; table in commit body of worker/ba-branch-audit): 85 worker/* branches. p3, pa, dp, nt, np LANDED; ar SUPERSEDED; 33 'PARTIAL' are mostly merged-then-rewritten work (line heuristic, e.g. removed HDR tools), not open work. Only real candidates: c7-notify-timer-spin 9ed6f4b0 (frame-callback pacing in notifications view, expiry cache; P3 countdown pacing landed later, likely supersedes) and tk .agents/handoff-draft.md (Phase 2 input). No rebase workers for the rest; all worker/* deleted after Phase 1 landing per owner rule.
- CS MERGED e8cb9162 (cold start: cloud-setup warm-up script; cloud-nix-prep --configure-onl); gate ok
- 02:40 CS merged e8cb9162, archived. OWNER saved the new environment setup script (runs scripts/dev/cloud-setup at boot, falls back to cloud-nix-prep on old checkouts). Briefs no longer start with cloud-nix-prep / git branch -f main. CS2 (Haiku) session_018eWcZA137qXuMbuKUFxeoQ: fresh-session timing vs < 120 s target, read-only -> 'CS2 done'.
- SEL MERGED 388599a0 (journey: select cases by crate reverse dependencies, name reach and co); gate ok
- 02:44 SEL merged 388599a0 (archived). CS2 done (archived): fresh session with boot prebuild: first verdict 6.4 s after first command (target < 120 s MET; start 1.1 s, test-crates -p wm 0.9 s, 0 Compiling); journey launcher 78 s of which recipe build phase 65 s with 0 Compiling -> sent to BS (nix outputs in journey recipe).
- 02:50 BS f338d3b: warm crate-test verdict already 0.8/1.0/2.6 s (leaf/colour/wm) -> 60 s target is decided by journeys, not compile. Kept: --no-doc in just test-crates, one flow build in journey; lld 3x slower, cgu/opt no gain. Merge FAILED: perf-doc trailer lost in squash (sent back: one commit + journey build-phase 65 s follow-up -> 'BS2 done'), and nix build in the gate worktree failed 'Git object not found' because the lead clone was shallow -> fixed by git fetch --unshallow (redo after any fresh lead clone).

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
