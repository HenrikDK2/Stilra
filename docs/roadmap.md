# Roadmap

Only current and missing work. Done work lives in `phase1.md` (behavior) and git history. Stages run in order; a stage starts when the one before it ends, except items marked parallel. Latency and footprint rules from `phase1.md` apply everywhere.

| Stage | Outcome | Status |
| --- | --- | --- |
| 1 | Features in flight: side panel, screen sharing, zero-copy/GPU renderer, file manager | now |
| 2 | Performance: beat every competitor, then the 5 % rule | now (parallel with 1) |
| 3 | Structure and maintainability review | after 2 |
| - | Hardware verification (owner TTY run) | anytime, owner |

## 1. Features in flight

Feature order: finish one before starting the next (its optimization phase included): side panel -> screen sharing -> zero-copy/GPU renderer -> file manager -> other missing features. Parallelize the current feature first; agents go to the next feature only when the current one has no independent work left.

### Side panel

Spec `phase1.md#panel`, design `design/panel/`.

- Missing: drawer and popovers, app icons from icon themes, D-Bus fd passing, optimization phase.
- Missing: app icons from icon themes, `ext_background_effect_v1` blur regions, PipeWire reconnect, D-Bus fd passing, optimization phase.

### Screen sharing

Design `design/screenshare/`, decision 0004, contract `research/2026-12-04-xdp-portal-contract.md`.

- Missing: PipeWire stream production (`streams` seam in `wm-portal`), picker, sharing indicator, Screenshot backend (stub).

### Files (file manager)

Spec `phase1.md#files`, design `design/files/` (slices S0-S22 there), decision 0005.

- Missing, in design order: S2 `shared-keymap`, S3 `wm-sys` additions → S1 `shared-config`, S5 `files-core`, S6 `shared-image` thumbnails → S7 app skeleton → S8, S9, S11, S12, S13, S14, S16 → S10 extract, S15 clipboard/drag → S22 compress, S17 decoders → optimization phase.

### Zero-copy and GPU renderer (decision 0003)

Plan `research/2026-12-04-zero-copy-gpu-plan.md`. GPU renderer S10 in flight: headless Vulkan renderer (`--renderer`) behind software default, numbers in `benchmarks/2026-12-04-s10-gpu-renderer.md`.

- Missing, in order: S7 plane planner + headless (after direct present), S8 KMS scanout, S11 GPU effects, S12 GPU HDR, S13 KMS GPU targets, S14 device-lost fallback, S4 bench items (udmabuf client mode, output-write row), `--renderer auto` as default only after it wins every row.

### Other missing features

- `xdg-desktop-portal` GlobalShortcuts over in-house D-Bus.
- Per-output "SDR vividness" 0-100 % (default 0).
- YCbCr surface rendering (`wp_color_representation_v1` with dmabuf).
- Brightness control scales reference white, not the PQ signal.
- Night light, ICC profiles.
- Screenshots and screencasts tone-map HDR to SDR unless the consumer negotiates HDR (with screen sharing).

## 2. Performance

No new features in this stream. Work follows one ranked list, weighted by how often each cost occurs.

Goal: fastest compositor on the market, every feature on. Frame budget is an alarm, never a target. Benchmark against KWin, sway, Hyprland, niri on this machine; beat each on every comparable row. Architecture changes (zero-copy, direct scanout, planes, GPU composition) are in scope when measured faster.

Latency is top priority, games first: minimal client-GPU-frame-done to photon for fullscreen and windowed games, with zero fps cost (throughput regressions rejected). Same priority for input latency: key/button press and mouse motion -> client delivery -> photon. Measure per stage: evdev event -> compositor read -> client delivery -> client commit -> fence signaled -> latch -> KMS commit -> scanout, p50/p99, at 120 Hz with VRR on and off, 1000+ Hz mice.

### Method

1. Measure every cost at 5120x1440@120 and 1920x1080, idle and under load: per-stage latency (input -> dispatch -> state -> compose -> present), CPU per frame and per event, memory per process/window/output, wakeups, startup, disk I/O, binary size. Include wallpaper, panel, XWayland, config reload, effects, floating drags.
2. Weight each cost by frequency from `benchmarks/usage-profile.md`.
3. Rank by cost x frequency. Overrides: missed frame budget or visible stall ranks first, then game frame-to-photon latency; continuous costs (memory, idle wakeups) weighted by time held.
4. `benchmarks/cost-ranking.md`: rank, cost, value, best competitor value, frequency, weighted impact, floor, where, cause, owner.
5. Take the top unowned row; profile, fix, measure; keep only wins beyond noise with no regression; one commit per change with before/after.
6. A pass = list top to bottom once, then re-measure and re-rank; record per-pass gains.

### Stop rule

First gate: every comparable row beats the best competitor (`scripts/bench-competitors`). Then passes continue until three in a row each gain under 5 % (total weighted impact, and no single row 5 % or more). Gains count only beyond noise. Rows at a proven hardware or kernel floor are excluded.

### Missing

- Re-measure open items of `research/2026-12-04-bench-overfit-audit.md` (sections 2 and 5: effects, HDR, wallpaper/shm) on realistic content.
- Quiet full `just bench` + `scripts/bench-competitors` on realistic content; regenerate ranking; next pass on losing rows.
- Known losing rows (last quiet run): CPU per callback vs sway pixman, PSS with one client, key p50/p99 at 1920x1080.
- Physical key-to-photon rig; record gap to software proxies.
- Tail-capable baselines (p99 noise under 5 %); regression gate in `just check`.
- Game latency path: direct scanout of the fullscreen game buffer (S8) and overlay planes for windowed games; latch the newest ready buffer at the last moment (fence-aware, non-blocking, drop superseded frames, mailbox semantics); repaint scheduling from measured compose time to just before vblank; VRR fullscreen; explicit sync (`linux-drm-syncobj-v1`); no compositor copy or extra queued frame on the game path; input-to-photon rig.
- Input latency path: read evdev on readiness and forward each event to the focused client immediately (never held until the next frame), batch by SYN_REPORT only; hardware cursor plane moved by its own KMS update, not by compose; relative pointer and pointer constraints for games; high-rate mice without per-event allocation or extra wakeups; realtime priority for the input thread of the main loop if measured.
- Candidates (rank by measurement): KMS evdev-to-commit; remaining copy for nonuniform translucent surfaces; wayland-rs dispatch allocations and flush batching; wallpaper decode/scale/transition peaks; XWayland first start (57 ms) and key delivery (27 µs vs 15 µs native); memory per window/output; binary size; hostile/slow clients, memory pressure, realtime priority.

## 3. Structure and maintainability review

Starts when stage 2 meets its stop rule. No features, no performance work.

1. Examine: structure, module boundaries, dependencies, build/test setup; coupling, ownership, duplication, oversized modules, inconsistent conventions, test/doc gaps. Input: code quality audit backlog (`research/2026-12-04-code-quality-audit.md` section 5): mass blank-line fix, Python reformat, per-module readability refactors, burning down `scripts/quality-baseline` and `#[expect]` quality markers.
2. Report and plan (owner approval gate): per change problem, benefit, scope, risk. Nothing implemented before approval.
3. Implement approved changes only, one reviewable commit each; behavior and interfaces preserved; flows protect boundaries; docs updated.
4. Verify: `just check`, `nix flake check`, `just bench` against the stage 2 baseline. Final summary: changes, checks, remaining risks.

## Hardware verification (owner)

Procedure: `hardware-test.md`. Unverified until run: KMS session, input devices, VRR (fullscreen cadence, range floor), HDR scanout (XR30, metadata, SDR fallback, VT restore), VRR + HDR flicker, calibration client on panel, nested/KMS frame pacing, KMS direct scanout (after S8). Exit: daily-usable TTY session on the 5120x1440@120 panel with baselines recorded.
