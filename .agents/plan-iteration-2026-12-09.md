# Plan: faster iteration (journeys, checks, internal tools)

## Context
Problems hit in the last sessions, with evidence:
- `files-restart` journey passes in **245 s per renderer** (today, `JOURNEY_TIMEOUT_SCALE=6`); every other case is 0.6–46 s. It is ~half of full-suite worker time (~1000 s) and would time out under the default 2× scale (180 s alarm).
- panel-dashboard failure was **masked**: `deadline()` re-arms a 1 s SIGALRM when the global budget is nearly spent; `captures.on_failure()` runs with it armed, and pure-Python `Frame.halve` (~5 s/1080p, 10–15 s loaded) is killed → no failure crop, only a faulthandler dump (`visuals.py:77-89`, `captures.py:87-130`, `frame_pixels.py:143-154`).
- Per-frame predicate cost starves 2-CPU workers: `Frame.parse` 19 ms + 3×6 MB copies per frame, `max_difference` slow path ~0.46 s full frame, called in per-frame predicates (186 sites). This feeds the flakes (panel-dock gap frames, panel-dashboard tray, GTK first_map, windows x11_activation, files-ops) that cost reruns.
- Every run boots greeter twice + session once, serial setup chain (`host.py:127-157, 289-290`); fixed sleeps ~20–30 s/suite; `cc`, three `nix build` evals (~3 s each) and two differing `cargo flow-build` calls on every `just journey`.
- `lint.py` stops at first failure: attribution masked a check-docs line-limit failure; today context-budget (handoff 81 > 80) hides all later rules. rustfmt rewrites before later failures. `check-docs` still runs `cargo metadata` twice.
- `just check` runs unscoped workspace clippy + 66 `cargo check -p` + release build; no path→journey selection; no result cache off `main`.
- `test-crates -p wlclient` / `-p seek` failed (real names `stilra-wlclient`, `stilra-seek`); no resolver. nextest is in the shell but unused.
- No durable timings anywhere (`scripts/dev/run` logs overwrite, no durations; journey phase times only shown on failure; `journey-durations.json` has no phases).
- Lead stop hook forced pushing a merge **before** gates finished (no "gates running" state, unlike worker `.target/worker/waiting`). `read.py FILE START END` arg order trap. Cloud nix 403 / nix can't read worktrees.

Outcome: measured, faster default loop — a Files-only change gated in a few minutes, full suite much shorter, no masked failures, no failed runs from tool ergonomics.

## Phases (each lands with before/after numbers from P0 timings)

### P0 Measure (first, small)
- `scripts/dev/run`: append `ts name seconds exit` to `.target/logs/timings.tsv`.
- Journey worker: record `build`, `setup`, `case`, `teardown` per run into `.target/journey-durations.json` (phases + scale + cpus); recipe prints build-phase seconds. Persist `check-gate.py` stage summary (L175) to timings.tsv.
- Run `JOURNEY_TIMING=20 just journey files-restart` and full suite once → baseline table in the plan doc.

### P1 Journey speed + correctness (`scripts/journey`, `scripts/fixtures`)
1. Failure path: `signal.alarm(0)` (and cancel faulthandler re-arm) at top of `captures.failure()`; stdlib fast downscale (row-pair/strided `bytes` slicing) for `fit`/`halve` and `frame_tool.py:149`. Crop always written.
2. `files-restart` root cause from P0 step timings (restart shard: `verify_restarts`, `resize_details`, `resize_sidebar`); fix the slow wait (expected: an expiring timeout or repeated Files cold start); target < 30 s.
3. Frame hot paths: zero-copy `Frame.parse` (memoryview), `until_frame(rect=…)` crop-first parse, fast `max_difference` (equal-bytes fast path + vectorised stdlib diff), `field_caret` without per-pixel row copies.
4. Replace fixed sleeps that stand in for "next repaint" (`files_compress.py` 0.5 s ×N, `window_indicator.py` 1.5 s, `files_scroll_feel` quiet checks, `seek_filter`) with frame/trace event waits; keep sleeps that are product dwell semantics (notification expiry), shortened via `WM_TEST_TIME_SCALE` where the product honours it.
5. Boot: return-to-greeter after logout only in cases that assert it (greeter-login/lock) instead of every run; one `stilra-logs` call in `inspect_diagnostics`; start independent setup steps concurrently (buses → {fixtures, pipewire/wireplumber, pulse, greeter}) then wait all readiness.
6. Recipe: skip `cc` when output newer than source; cache `nix build` outputs by flake-lock hash (reuse `scripts/dev/dev` key logic); merge the two `cargo flow-build` calls if P0 shows rebuild thrash.
7. Only after 1–6, re-measure; then decide `TIMEOUT_SCALE` and `JOURNEY_WORKERS` defaults for 4-CPU boxes from data (no blind change).

### P2 Selection (run only what a change touches)
- `just journey --changed [BASE]`: map changed paths → cases via the surface map in `check-journey.py` + `journey-list`; unmapped or global files (Cargo.lock, flake, scripts/journey core, wm) → full suite.
- `just test-crates --changed`: reuse `affected_crates()` (`scripts/checks/lint_rust.py:48`).
- `just check`: scope `lint-clippy` and `check-packages` to the affected set (workspace fallback rules from `lint_rust.py:48-89`); drop the duplicate full `lint-preflight` pass (already cached by lint).
- New `just gate [--changed]`: lint + affected tests + affected journeys in parallel slots, one summary with per-stage seconds and log paths — the single command for workers and lead merges. Update worker.md/lead.md/verification.md gates to it.

### P3 Tool ergonomics
- `lint.py`: collect all rule failures and report together (no early return/`sys.exit` at L23/L26/L42 and per-check); rustfmt runs first, reports which files it rewrote.
- `check-docs`: skip `check-deps`/`check-crates` (`cargo metadata`) unless a manifest changed.
- `test-crates`: resolve `-p` by package name, short name (`stilra-` prefix) or directory via one cached `cargo metadata`; nearest-match error before cargo starts. Switch to `cargo nextest` (doctests run separately, only for crates that have them); keep sandbox wrapper.
- Result cache: extend `check_gate_cache.py` from main-only to any clean tree, keyed tree-hash + env key + renderer/scale, for lint, affected tests and journeys; written only by the local gate runner (lead re-runs stay independent; cache only skips the lead's own repeated runs of an identical tree). Never cache failures.
- Lead stop hook: accept a `.target/lead/gating` live-PID file (mirror worker `waiting`) so merges are pushed only after gates pass.
- `read.py`: usage line with argument order on bad args; token-guard refusal text already lists alternatives (keep).
- `sandbox`: skip `cargo fetch --offline` when a stamp is newer than Cargo.lock.

### P4 Flakes (after P1 frees CPU)
- panel-dock gap frames, panel-dashboard tray_layouts (inherits leftover global budget → give it its own deadline), GTK `first_map`, windows x11_activation stale "latest frame" barrier (use a frame-sequence barrier), files-ops. Each: root cause, fix, then `just journey <case>` ×10 both renderers with 0 failures.
- panel-dashboard currently fails on main (vulkan, dock-launch step) — first item.

### P5 (optional, decide from P0/P1 data) Boot once, run many
- `host.run` already takes a case list; group short cases with identical env/config into one boot. Only if boot+teardown still dominates small cases after P1.5.

## Execution
- Owner decision (overrides 03:27 for this plan): 2 workers in parallel (Sonnet latest, medium, auto, tag stilra-perf, base = current main SHA) — W-J owns `scripts/journey`, `scripts/fixtures`, `.justfile` journey recipe (P0 journey part, P1, P4); W-T owns `scripts/checks`, `scripts/dev`, `scripts/hooks`, rest of `.justfile`, workflow docs (P0 run/check part, P2, P3); P2 journey selection lands in W-J after W-T's `gate` recipe. SC2 and K3 keep running; W-J/W-T avoid their paths. Plan saved to `.agents/plan-iteration-2026-12-09.md`; handoff records both sessions.
- Lead fixes the live handoff 81-line context-budget failure immediately (not part of workers).

## Verification
- Baseline vs after table from timings.tsv/journey-durations.json: full suite wall + worker-seconds, files-restart, setup/teardown per run, lint (warm/cold), check-docs, test-crates, `just check` stages.
- Targets: files-restart < 30 s; full suite worker time −40 %; Files-only change `just gate --changed` < 5 min on 4-CPU cloud; check-docs < 1 s warm without cargo; lint reports every failing rule in one run.
- Forced-failure journey (inject a failing predicate near budget end) writes a failure crop.
- Selection safety: a change to `Cargo.lock` or `scripts/journey/host.py` selects the full suite; a docs-only change selects no journeys.
- Flakes: ×10 runs both renderers, 0 failures. Full `just check` on main at end; owner test build unchanged in behavior.
