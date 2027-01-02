# Stilra Refactor Master Plan & Live Progress Tracker

Complete, resumable architecture refactor plan and live progress ledger agreed during `/grill-me`. Any fresh agent or session can resume directly from this file without prior chat context.

---

## 1. Header & Resume Protocol (For Any Next Agent)

- **Branch:** `refactor/opt-switches-and-instant-files-sizes` (single long-running branch cut from `origin/dev` @ `abcad0f`, pushed to `origin` after every verified wave checkpoint).
- **Primary references:** [architecture](development/architecture.md), [coding style](development/coding-style.md), [thin crates](development/thin-crates.md), [quality gates](development/quality-gates.md), [checks](development/checks.md), [performance](development/performance.md), [source map](reference/source-map.md).

### How to Resume Immediately

1. Verify branch state and recent commits:
   ```sh
   git status -s
   git log --oneline origin/dev..HEAD
   ```
2. Read the [Wave-by-Wave Execution Checklist](#5-wave-by-wave-execution-checklist-live-progress-tracker) below and select the first `[~]` (in progress) or `[ ]` (pending) item.
3. Follow the **Two-Step Wave Rule** and **Zero-Tolerance Performance Proof Bar** in [Section 2](#2-agreed-architecture--engineering-contracts-all-owner-approved) for every subsystem.
4. Run verification before advancing:
   - `.target/debug/stilra-dev health` (plus `check-lines`, `check-structure`, `check-dead-pub`, `check-perf`, `check-docs`, `check-crates`, `opt lint`).
   - Targeted `cargo test` (and `--features stilra-sys/test-switches` where relevant) + `cargo clippy` with zero warnings.
   - Before/after microbenches (median, p95, worst + `--counters`) and `CountingAlloc` zero-alloc hot-path tests.
5. Obtain an independent review of the integrated wave diff.
6. Update this file (`docs/roadmap.md`) with commit hashes, verified benchmark deltas, and updated crate line counts, commit locally, and push the checkpoint to `origin/refactor/opt-switches-and-instant-files-sizes`.

> **Harness & Remaining Queue Note:** This branch uses `agent task` (`.agent.toml`) with `export PATH="$HOME/.local/bin:$PATH"`. If resuming in the existing VM, run `agent task` directly; if resuming on a fresh clone/VM without local harness task state, run `agent task` to initialize and add the remaining Wave 4–6 and Merge & CI tasks from this roadmap. `tools/scripts/checks/baselines/crate-size-caps` tracks any oversized runtime crate; it has no entries.

---

## 2. Agreed Architecture & Engineering Contracts (All Owner-Approved)

### Runtime Crate Ceiling (`<= 5,000` `src/` Lines)

- Every runtime crate in `packages/` and `libs/` must be **<= 5,000 total `src/` lines** using the exact counting method of [thin-crates](development/thin-crates.md) (all Rust lines under each workspace member's `src/`, including inline tests; deepest workspace member owns nested paths).
- **Exclusions:** test harnesses (`stilra-journey`, `stilra-journey-boot`, `stilra-fakes`, `stilra-test`, `stilra-unit`, `stilra-unit-macros`, `stilra-wm-control`, `stilra-fixtures`) and `tools/*`.
- **Enforcement:** Hard-enforced in `tools/dev/` via a shrink-only ledger in `tools/scripts/checks/baselines/crate-size-caps` until empty (zero new rows, zero line-count increases).

### God-Struct Decomposition (Hybrid by Heat)

- **Hot compositor/rendering loops:** Decompose via explicit narrow `&mut` sub-contexts.
- **Cold UI/app features:** Decompose via pure state/action modules.
- **Dispatch & boundary rule:** **ZERO `dyn` on hot paths**. Hot cross-crate helpers must be marked `#[inline]` or stay in-crate.

### Zero-Tolerance Performance Proof Bar

Every wave executes in **two bisectable commits per subsystem**:

1. **Commit 1 — Audit & Optimize In Place:** Audit every line for state-of-the-art performance, simplify, deduplicate, and optimize in place. Prove with before/after microbenches (median, p95, worst + `--counters`) and `CountingAlloc` zero-alloc unit tests on hot paths.
2. **Commit 2 — Extract `<= 5,000`-Line Crate(s):** Extract focused `<= 5,000`-line crate(s) and re-run the same microbenches and `CountingAlloc` tests to prove **zero regression** across the new crate boundaries.

- Every touched line is audited for state-of-the-art performance.
- **Zero previous optimizations may ever be removed.**

### Error Handling & Panic Safety

- **Zero external error crates** (no `thiserror`, no `anyhow`).
- Use zero-dependency typed domain `Error` enums implementing `Display` + `std::error::Error` (with `source()`), plus `io::Result` at I/O edges.
- Zero out `error-result-baseline` (`11 -> 0`) and `quality-baseline` (`27 -> 0`).
- Audit and eliminate swallowed errors (`let _ =`, silent `.ok()`).
- Enable `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]` (non-test code) on every refactored crate.

### Logging & Profiling Diagnostics (Zero Hot-Path Overhead)

1. Structured error-chain logging + rate-limited repeat suppression in `stilra-log` + automatic slow-op/stall warnings (e.g., main-loop block >16 ms, slow KMS/D-Bus/disk ops).
2. Lock-free fixed-size in-memory flight-recorder ring in `stilra-log`, dumped on error/crash/report (**0 heap allocations in steady state**, proved by `CountingAlloc`).
3. Unified app-side profiling/tracing spans and gauges (preserving all existing journey stderr trace assertions).
4. Upgraded `stilra report` / crash bundle collecting recent error logs + flight-recorder tail + dropped-log counts + redacted config/hardware summary.

### Owner-Approved Protected Tooling & Doc Policy

Authorized edits in this refactor:

- **`tools/dev/`:**
  - Enforce the `<= 5,000`-line runtime crate cap with a shrink-only ledger in `tools/scripts/checks/baselines/crate-size-caps`.
  - Add strict `COMPONENT_TIERS` for `stilra-files`, `stilra-panel`, `stilra-screenshot`, and (once split in Wave 3) `stilra-task-manager`, plus `SYS_EDGES` acyclic ordering for `sys-vulkan-*`.
  - Add `hw-only` / `untested` `opt!` switch policy in `opt.rs`.
  - **Exempt all roadmaps under `docs/` from the 400-word doc budget** (`docs_style.rs` + docs and tests), keeping the 400-word cap on regular guides and preserving link, reachability, and unfree checks.
- **`tools/scripts/checks/baselines/*`:** Shrink/empty debt ledgers (`error-result-baseline`, `quality-baseline`, `crate-size-caps`).
- **`nix/lib/audited-hashes.nix`:** Re-pin `Cargo.lock` per crate split.

### Hardware Verification Boundary

- The cloud VM has **no GPU, display, KVM, or Nix**.
- CPU, allocation (`CountingAlloc`), and I/O microbenches prove **Waves 1–3** in the cloud VM.
- **Wave 4–5+** real GPU/KMS/VRAM/pacing changes require owner `tty-check` and staging CI hardware confirmation before final sign-off.

---

## 3. Completed Pre-Wave Progress (Already Committed on Branch)

- `[x]` **`2a52dbc`** — Retired all 24 expired (15-day) `opt!` switches preserving 100% of optimized `true` paths (`stilra-dev opt lint` green: 43 remaining); fixed `peek/tests.rs` clippy warning and `shm_holds/imports.rs` quality finding.
- `[x]` **`a36d63b`** — Instant `stilra-files` item & folder size calculation:
  - Frame-1 inline stat (`<= 2,048` entries) + cached folder sizes on all sort columns.
  - Persistent non-`SCHED_IDLE` concurrent shallow-first `FolderSizePool`.
  - Zero-alloc `openat` + `getdents64` + `statx` in `stilra_sys::stat_at::walk` with stepwise TOCTOU-safe opens & mount checks.
  - Subtree tainting/memoization + async bounded `0o600` disk cache.

### Verified `files-ops` Benchmarks (`a36d63b`)

| Benchmark | Before | After | Speedup / Delta |
| --- | ---: | ---: | --- |
| `folder-size/large-5000` | 7.91 ms | 5.00 ms | **1.58×** |
| `workload/first-small` (median) | 8.45 ms | 0.21 ms | **40.2×** |
| `workload/first-small` (p95) | 10.92 ms | 0.33 ms | **33.1×** |
| `workload/all-20-small` | 12.60 ms | 0.90 ms | **14.0×** |
| `workload/total` | 12.60 ms | 4.83 ms | **2.61×** |
| `listing` bench | baseline | baseline | Zero regression |

---

## 4. Inventory of All 15 Oversized Runtime Crates (`src/` Lines at `a36d63b` → Target `<= 5,000`)

All 15 runtime crates exceeding the `5,000`-line `src/` ceiling at `a36d63b` (total: **358,867** `src/` lines):

| # | Crate Path | Lines (`a36d63b`) | Biggest Submodules | Planned Extraction Targets (`<= 5,000` Each) | Wave | Status |
| ---: | --- | ---: | --- | --- | --- | --- |
| 1 | `packages/stilra-wm/main` | 131,437 | `render/` 36.6k, `handlers/` 24.7k, `backend/` 18.7k, `commit/` 14.3k, `capture/` 9.7k, `testing/` 6.2k, `state/` 4.2k, `input/` 3.4k, `profile/` 2.6k, `session/` 2.5k | Focused `wm-*` crates: render sub-crates, handlers sub-crates, `backend-kms`/`headless`, `commit-shm`/`dmabuf`/`sync`, `capture-runtime`, testing harness crate, thin wiring root (`<= 5k`) | 6A–6F | `[ ]` |
| 2 | `packages/stilra-files/main` | 41,238 → **4,320** | `services/` 1.0k, `ops_ui/clipboard/wayland/` 1.3k, `host/` 0.4k, `window/` 0.3k, `instance/` 0.3k | Extracted 14 `<= 5,000`-line crates (`files-properties` **2,616**, `files-sidebar` **2,768**, `files-sharing-ui` **3,595**, `files-network-ui` **4,119**, `files-dialogs` **4,634**, `files-ops-ui` **483**, `files-menu` **1,980**, `files-navigation` **1,523**, `files-view` **2,922**, `files-picker` **971**, `files-app-state` **3,184**, `files-app-nav` **4,082**, `files-app-ops` **2,941**, `files-app-input` **4,216**) + thin binary root (**4,320**); removed from `crate-size-caps` | 2 | `[x]` |
| 3 | `packages/stilra-wm/profile` | 32,648 → **3,550** | `memory_diagnostics/` 1.8k, `memory/` 1.7k, `session_segments/` 1.6k, `evaluate/` 1.5k, `proc/` 1.5k, `idle_budget/` 1.5k, `report/` 1.4k, `perf/` 1.3k, `stacks/` 1.1k, `memory_tree/` 1.1k, top-level 5.1k | Extracted `profile-base` **1,970**, `profile-symbols` **2,502**, `profile-proc` **3,698**, `profile-memory` **4,709**, `profile-frames` **4,298**, `profile-gpu` **2,477**, `profile-stacks` **4,637**, `profile-trace` **3,892**, `profile-report-cli` **1,230**, leaving thin `stilra-profile` (**3,550**); removed from `crate-size-caps` | 5 | `[x]` |
| 4 | `packages/stilra-panel/main` | 27,583 → **4,964** | `drop/`, `host/`, `rail_actions/`, thin root | Extracted `panel-dashboard` (**3,749**), `panel-dashboard-ui` (**2,721**), `panel-zerotier-ui` (**3,042**), `panel-session` (**3,054**), `panel-rail-tray` (**2,978**), `panel-rail` (**1,255**), `panel-render` (**4,842**), `panel-input` (**926**), thin root (**4,964**); removed from `crate-size-caps` | 3 | `[x]` |
| 5 | `libs/platform/sys-vulkan` | 24,970 | `vk/` 25.0k | Layered `sys-vulkan-*` crates (`sys-vulkan-device`, `sys-vulkan-memory`, `sys-vulkan-import`, `sys-vulkan-pipelines`, `sys-vulkan-effects`, `sys-vulkan-canvas`), `SYS_EDGES` acyclic ordering, `stilra-sys-vulkan` facade re-exporting public APIs | 4 | `[x]` |
| 6 | `packages/stilra-files/ops` | 23,417 → **3,833** | `lanes/` 2.0k, `properties/` 0.7k, `loader/` 0.5k, `listing/` 0.3k, `places/` 0.2k | Extracted `files-folder-size` (**1,740**), `files-archiver` (**1,752**), `files-thumb` (**2,111**), `files-network-ops` (**2,280**), `files-devices` (**3,055**), `files-transfer` (**3,942**), `files-fileops` (**4,747**), thin `files-ops` coordinator (**3,833**); removed from `crate-size-caps` | 2 | `[x]` |
| 7 | `packages/stilra-task-manager/main` | 16,300 → **4,290** | `runtime/` 1.7k, `tests/` 2.0k, `bin/` 0.2k | Extracted `task-core` (**829**), `task-metrics` (**4,366**), `task-views` (**4,370**), `task-paint` (**3,316**), leaving thin `stilra-task-manager` root (**4,290**); removed from `crate-size-caps` | 3 | `[x]` |
| 8 | `packages/stilra-wm/portal` | 11,826 → **4,623** | `shortcuts/`, `capture/`, `dbus/`, `compositor/`, `screenshot/` | Extracted `wm-portal-core` (**1,520**), `wm-portal-capture` (**2,742**) and `wm-portal-shortcuts` (**3,310**), leaving the `stilra-portal` daemon (**4,623**); removed from `crate-size-caps` | 5 | `[x]` |
| 9 | `packages/stilra-wm/kms` | 1,304 (was 10,707) | `kms-plan` 4,662, `kms-scanout` 1,911, `kms-heads` 1,599, `kms-timing` 1,496, `kms/api` 381 | `wm-kms-plan`, `wm-kms-scanout`, `wm-kms-heads`, `wm-kms-timing`, thin `wm-kms` (all `<= 5k`) | 5 | `[x]` split; hardware unverified |
| 10 | `packages/stilra-wm/portal-picker` | 8,675 → **4,346** | `host/` 1.7k, `bind/` 1.3k, top-level 4.8k | Extracted `wm-portal-picker-ui` (**4,565** lines) from `wm-portal-picker` (**4,346** lines); removed from `crate-size-caps` | 5 | `[x]` |
| 11 | `packages/stilra-files/share-guard` | 7,678 → **4,544** | `daemon/` 2.9k, top-level 1.6k | Extracted `stilra-share-guard-policy` (**3,569** lines) + `stilra-share-guard` (**4,544** lines); removed from `crate-size-caps` | 2 | `[x]` |
| 12 | `packages/stilra-panel/system` | 6,710 → **1,394** | `alerts/` 0.4k, `lib.rs` 0.3k, `brightness/` 0.2k, `events`/`vpn`/`bluetooth` | Extracted `panel-zerotier-model` (**1,859**) and `panel-zerotier-service` (**3,909**), leaving `panel-system` (**1,394**); removed from `crate-size-caps` | 3 | `[x]` |
| 13 | `packages/stilra-screenshot/editor` | 5,449 → **4,052** | editor canvas / annotations / toolbar | Extracted `screenshot-annotations` (**1,126**) and `screenshot-toolbar` (**912**), leaving `stilra-screenshot-editor` (**4,052**); removed from `crate-size-caps` | 3 | `[x]` |
| 14 | `packages/stilra-wm/profile-report` | 5,205 → **4,036** | `frames/` 2.9k, `gauges/` 0.5k | Extracted `wm-profile-memory` (**1,213**), leaving `wm-profile-report` (**4,036**); removed from `crate-size-caps` | 5 | `[x]` |
| 15 | `packages/stilra-wm/session` | 5,024 → **5,000** | `report/` 2.1k, `spawn/` 1.1k, `bin/` 0.8k, `idle/` 0.6k | Trimmed to the `5,000` ceiling; removed from `crate-size-caps`; audited and hardened in Wave 5 | 1A/5 | `[x]` |

**Progress:** **14 of 15 oversized runtime crates DONE** (`sys-vulkan`, `wm-session`, `share-guard`, `files-ops`, `files/main`, `screenshot/editor`, `panel/system`, `task-manager/main`, `panel/main`, `wm-portal`, `wm-portal-picker`, `wm-kms`, `wm-profile-report`, `stilra-wm/profile`); **none remaining** in `tools/scripts/checks/baselines/crate-size-caps`.

### Wave 5 benches: portal and session

Dev profile (unoptimized), cloud VM. Cells are median / p95 / worst in ns, then allocations per operation from `--counters`.

| Bench | Before | After audit | After split |
|---|---|---|---|
| `capture/frame_cycle_4_rects` | 190 / 192 / 194, 0 | 194 / 196 / 197, 0 | 189 / 191 / 194, 0 |
| `capture/frame_cycle_40_rects` | 2414 / 2448 / 2467, 0 | 2484 / 2538 / 2547, 0 | 2466 / 2477 / 2491, 0 |
| `permissions/grants_encode_64` | 238180 / 240947 / 243509, 713 | 89759 / 90587 / 92253, 1 | 86668 / 87048 / 87311, 1 |
| `permissions/grants_decode_64` | 264027 / 268801 / 270208, 448 | 116809 / 118996 / 120664, 192 | 119172 / 120797 / 121915, 192 |
| `permissions/random_hex_16` | 5038 / 5095 / 5119, 19 | 2066 / 2087 / 2106, 1 | 1997 / 2009 / 2016, 1 |
| `shortcuts/store_encode_256` | 468389 / 472272 / 478415, 1290 | 162444 / 164300 / 168403, 1 | 159036 / 161459 / 163329, 1 |
| `shortcuts/store_decode_256` | 487365 / 489704 / 494106, 1024 | 215594 / 216735 / 217098, 768 | 213330 / 215067 / 216187, 768 |
| `shortcuts/store_unchanged_256` | 5877 / 5982 / 6059, 0 | 2893 / 3794 / 4057, 0 | 2918 / 2952 / 3007, 0 |
| `shortcuts/list_reply_32` | 77249 / 78268 / 93290, 496 | 76851 / 88037 / 104138, 495 | 76760 / 77144 / 77572, 495 |

After the split, `random_hex_16` moved to `stilra_os::random::hex`: median 879 ns, 2 allocations, 48 bytes.

| Bench | Before | After audit |
|---|---|---|
| session `report/write_2000_rows` | 2203792 / 2325937 / 2485619, 140 | 2121499 / 2224337 / 2293659, 140 |

---

## 5. Wave-by-Wave Execution Checklist (Live Progress Tracker)

### Wave Status Summary

| Wave | Scope | Status | Verification Env | Checkpoint Commit |
| --- | --- | --- | --- | --- |
| Pre-Wave | Retire 24 expired `opt!` switches + instant `stilra-files` sizes | `[x]` DONE | Cloud VM | `2a52dbc`, `a36d63b` |
| Wave 1 | Logging/flight-recorder, tooling/policy, 14-day `opt!` switches, zero baselines | `[x]` DONE | Cloud VM | `4760492`, `ed78ec8`, `61d284c` |
| Wave 2 | `stilra-files` (progressive sizes, lookahead, audit + splits) | `[x]` DONE | Cloud VM | `152d864`, `9736264`, `f75ae10`, `4f632b8`, `acb1a8d` |
| Wave 3 | Desktop apps (`panel`, `task-manager`, `screenshot/editor`) | `[x]` DONE | Cloud VM | `6118ada`, `2a7873b`, `b3a439e`, `8c42f37`, `119b427` |
| Wave 4 | `libs/platform/sys-vulkan` (`sys-vulkan-*` layered split) | `[x]` DONE (HW `tty-check` pending) | Cloud VM + HW `tty-check` | `ad32907`, this branch |
| Wave 5 | `stilra-wm` peripheral crates (`profile-report`, `portal-picker`, `kms`, `portal`, `profile`) | `[ ]` PENDING | Cloud VM + HW `tty-check` | — |
| Wave 6+ | `stilra-wm/main` (`130.5k -> <= 5k` per crate, steps 6.0–6.6) | `[~]` size goal met; steps and checks open | Cloud VM + HW `tty-check` | — |
| Merge & CI | Fast-forward `dev`, merge `dev` → `staging`, fix all CI failures, PR `staging` → `main` (`promote-staging`) | `[ ]` PENDING | GitHub Actions CI | — |

---

### Wave 1 — Foundation (`[x]` DONE)

- `[x]` **1A: Logging, Flight Recorder, Stall Warnings & Diagnostic Bundle** (`libs/support/log` + `packages/stilra-wm/session/src/report/`)
  - Lock-free fixed-size flight-recorder ring in `stilra-log` (**0 heap allocs** in steady state, proved by `CountingAlloc`).
  - Structured error-chain logging + rate-limited repeat suppression.
  - Zero-alloc `StallGuard` slow-op records (e.g., main-loop block >16 ms, slow KMS/D-Bus/disk ops).
  - Upgraded `stilra report` bundle (recent error logs + flight-recorder tail + dropped-log counts + redacted config/hardware summary).
- `[x]` **1B: Tooling & Policy Enforcement** (`tools/dev/`, `tools/scripts/checks/baselines/`, `docs/development/`)
  - **Exempt all roadmaps under `docs/` from the 400-word doc budget** (`docs_style.rs` + docs and tests), keeping the 400-word cap on regular guides and preserving link, reachability, and unfree checks.
  - Hard-enforce the `<= 5,000`-line runtime crate cap with a shrink-only ledger in `tools/scripts/checks/baselines/crate-size-caps` (14 remaining after `packages/stilra-wm/session` reached 4,994 lines).
  - Add `hw-only` / `untested` `opt!` switch policy in `opt.rs`.
  - Scaffold `COMPONENT_TIERS` for `stilra-files`, `stilra-panel`, and `stilra-screenshot` (`stilra-task-manager` has only `main/` until Wave 3 splits it).
- `[x]` **1C: Retire Accepted 14-Day `opt!` Switches**
  - Retired all 23 accepted/proven 14-day switches preserving 100% of fast paths (`files-list-fused-stat`, `files-meta-stat-at`, `files-sort-once`, `files-thumb-parallel`, `files-history-cap`, `files-heap-tune`, `font-mmap-files`, `font-shape-plan-cache`, `animations-config-cache`, `scroll-blit-fractional`, `scroll-snap-fractional`, `jpeg-dct-scale`, `image-view-prefetch`, `dump-rollup-from-smaps`, `dump-kernel-on-worker`, `profile-lane-packed`, `profile-dump-freeze`, `profile-capture-spill`, `evdev-short-read`, `login-handoff-copy`, `panel-minute-heap-trim`, `shared-fence-timer`, `vk-global-priority`).
  - Tagged all 10 remaining 14-day switches (`overlay-translucent-blend`, `vrr-cursor-only`, `kms-hw-gamma`, `kms-damage-clips`, `dmabuf-scanout-feedback`, `vk-pipeline-cache`, `vk-pipeline-prebuild` as `hw-only`; `sdr-stage-effective`, `xdg-suspended-state`, `launcher-index-cache` as `untested`) so `stilra-dev opt lint` stays green past 2027-01-01 (`20` switches remaining).
- `[x]` **1D: Zero Out Debt Baselines**
  - Replaced all 11 `Result<_, String>` pub APIs with zero-dep typed `Error` enums (`error-result-baseline`: `11 -> 0`).
  - Cleared all 27 `quality-baseline` items (`27 -> 0`).
  - Enabled `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]` (non-test code) on clean Wave 1D touched leaf crates (`stilra-display`, `stilra-keymap`, `wm-input`, `stilra-wallpaper`).
- `[x]` **Wave 1 Checkpoint:** Full tests + `CountingAlloc` + microbenches + `.target/debug/stilra-dev health` + independent review + update `docs/roadmap.md` + push `refactor/opt-switches-and-instant-files-sizes` (`4760492`, `ed78ec8`, `61d284c`).

---

### Wave 2 — `stilra-files` (`[x]` DONE)

- `[x]` **2A:** Add ~100 ms progressive in-place running sizes for cold giant folders (no row-jumping in Size sort until final total) and cancellable idle lookahead pre-warming of visible subfolders (`files-core` `FolderSizes` state machine + `FolderSizePool` progressive updates).
- `[x]` Two-step audit/optimize -> extract splits (`<= 5,000` lines each), deduplication, error/logging audit, and `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]`:
  - `[x]` **2B:** `packages/stilra-files/share-guard` (`7,678 -> 4,544` + `stilra-share-guard-policy` `3,569`; removed from `crate-size-caps`, `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]`, `PolicyError`, `stilra-log`, and `CountingAlloc` zero-alloc hot-path tests)
  - `[x]` **2C:** `packages/stilra-files/ops` (`23,417 -> 3,833` + `files-folder-size` `1,740`, `files-archiver` `1,752`, `files-thumb` `2,111`, `files-network-ops` `2,280`, `files-devices` `3,055`, `files-transfer` `3,942`, `files-fileops` `4,747`; removed from `crate-size-caps`, `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]` on all 8 crates, `StallGuard` on slow disk/GVfs/SMB/listing ops, `Vec::with_capacity` thumb decode pre-alloc, direct URI formatting, `CountingAlloc` + microbench zero-regression verified)
  - `[x]` **2D:** `packages/stilra-files/main` (`41,224 -> 4,320`; removed from `crate-size-caps`; extracted 14 `<= 5,000`-line crates: `files-properties` `2,616`, `files-sidebar` `2,768`, `files-sharing-ui` `3,595`, `files-network-ui` `4,119`, `files-dialogs` `4,634`, `files-ops-ui` `483`, `files-menu` `1,980`, `files-navigation` `1,523`, `files-view` `2,922`, `files-picker` `971`, `files-app-state` `3,184`, `files-app-nav` `4,082`, `files-app-ops` `2,941`, `files-app-input` `4,216`; `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]` on all extracted crates, static zero-cost `Host`/`HostOps` dispatch, `CountingAlloc` zero-alloc hot-path tests in `files-view` and `files-navigation`)
- `[x]` Re-pin `nix/lib/audited-hashes.nix` for Wave 2B/2C/2D workspace crates.
- `[x]` **Wave 2 Checkpoint:** Before/after microbenches + `CountingAlloc` + full tests + `stilra-dev health` + independent review + update `docs/roadmap.md` + push (`152d864`, `9736264`, `f75ae10`, `4f632b8`, `acb1a8d`).

---

### Wave 3 — Desktop Apps (`[x]` DONE)

- `[x]` Audit, optimize, deduplicate shared code into `libs/`, wire unified app tracing & stall warnings, enable `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]`, and execute two-step splits (`<= 5,000` lines each):
  - `[x]` **3A:** `packages/stilra-screenshot/editor` (`5,449 -> 4,052`; removed from `crate-size-caps`; extracted `screenshot-annotations` `1,126` and `screenshot-toolbar` `912`; zero-dep typed `Error` enum replacing `Box<dyn Error>`; `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]` on non-test code across all 3 crates; `StallGuard` on capture/PNG encode/write/clipboard ops; zero-alloc inline `Toolbar` items, stack `Differences` in `paint/partial.rs`, stack readout formatting in `CropFrame::paint_readout` & `toolbar/context.rs`, static generic toolbar feedback eliminating `dyn Fn` on hot paint path, reciprocal-division unclamped `blur_line` (**2.16×** faster: `1.31 ms -> 606 µs`, `6 -> 0` allocs), `partial/repaint_4k_drag` `5 -> 0` allocs, `CountingAlloc` zero-alloc hot-path tests in `screenshot-annotations` and `stilra-screenshot-editor`, and `nix/lib/audited-hashes.nix` re-pinned)
  - `[x]` **3B:** `packages/stilra-panel/system` (`6,710 -> 1,397`; removed from `crate-size-caps`; extracted `panel-zerotier-model` `1,860` and `panel-zerotier-service` `3,941` in strict acyclic `COMPONENT_TIERS` order; deduplicated `valid_interface` and ZeroTier ID helpers into `stilra-network-api`; zero-dep typed `NicknameError` + `Display`/`Error` on `metrics::Unavailable`; `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]` on non-test code across all 3 crates; eliminated swallowed errors in `vpn.rs`, `worker.rs`, and `nicknames.rs` with `stilra-log`; wired `StallGuard` on D-Bus/backlight/ZeroTier socket/netlink/CLI/probe/lookup/metrics/nickname ops; zero-alloc stack-buffer `Nicknames::get` (**1.90×** faster: `6.37 µs -> 3.35 µs`, `64 -> 0` allocs), zero-alloc stack-buffer `neighbors::usable` (**1.42×** faster: `14.2 µs -> 9.99 µs`, `128 -> 0` allocs), byte-scanned `metrics::parse` (**1.14×** faster: `193 µs -> 169 µs`), `live_peers_64` (**1.30×** faster: `130 µs -> 99.7 µs`, `867 -> 535` allocs); `CountingAlloc` zero-alloc hot-path tests in `panel-zerotier-model` and `panel-zerotier-service`; `nix/lib/audited-hashes.nix` re-pinned)
  - `[x]` **3D:** `packages/stilra-panel/main` (`27,579 -> 18,747 -> 4,964`; removed from `crate-size-caps`)
    - `[x]` **3D-1 (Audit + Dashboard & ZeroTier extraction):** Audited hot paths, errors, and logging across `packages/stilra-panel/main/src/`; deduplicated zero-alloc `StackBuf` into `stilra-os-api`/`stilra-os`; extracted `panel-dashboard` (`3,749` src lines: controls, detail models, drawer layout/card/expand/tiles/media, `ServiceView`, zero-dep typed `PanelError`), `panel-dashboard-ui` (`2,721` src lines: drawer/card/calendar/live painting with static `AppIconPainter`, calendar, live capture popover, popup clip/shown), and `panel-zerotier-ui` (`3,042` src lines: ZeroTier service client, input/rename/menu, painting, watch) in strict acyclic `COMPONENT_TIERS` order (all using thin `stilra-os-api`); enabled `#![forbid(unsafe_code)]` and `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]` on all 3 extracted crates; shrunk `packages/stilra-panel/main` from `27,579` to `18,747` src lines (`crate-size-caps` tightened `27700 -> 18900`); replaced `Vec::remove(0)` with `VecDeque::pop_front()` in ZeroTier command queue, eliminated non-test `.expect()` panics in `details/rows.rs`, `live.rs`, and `render/screen/paint.rs`, logged ZeroTier unavailability via `stilra-log`, wired `StallGuard` on `Screen::paint`, `Popup::paint`, `Services::command`, and ZeroTier `receive`/`send`; eliminated per-frame heap allocations in drawer/calendar/pairing/ZeroTier painting (`dashboard/paint_drawer` `1 -> 0` allocs, `dashboard/paint_calendar` `2 -> 0` allocs, `zerotier/paint_members_16` `36 -> 34` allocs `121 µs -> 113 µs`, `zerotier/paint_peers_16` `42 -> 41` allocs, `panel/damage_clips_24` `434 ns -> 402 ns` `0` allocs, `zerotier/lookup_and_height_16` `87.3 ns -> 70.9 ns` `0` allocs); added `CountingAlloc` zero-alloc hot-path tests in `packages/stilra-panel/main/tests/hot_path_alloc.rs`; re-pinned `nix/lib/audited-hashes.nix`.
    - `[x]` **3D-2 (Remaining rail/session/render/status/input extraction):** Extracted `panel-session` (`3,054` src lines: config, desktop model/launches/spaces/events, services/providers/apps/clock), `panel-rail-tray` (`2,978` src lines: rail widgets/layout/status/overflow/live/focus, adaptive tray, app menus, tooltips, dock pinning, rail actions), `panel-rail` (`1,255` src lines: `Content`, rail/tray/menu painting, window previews, drop preview types), `panel-render` (`4,842` src lines: `Screen`, `Popup`, `PanelQueue`, damage/reflow/paint, drawer/details/calendar/ZeroTier screen integration, idle icon loader), and `panel-input` (`926` src lines: keyboard, rail/pointer/cursor input routing) in strict acyclic `COMPONENT_TIERS` order using thin leaf deps (`stilra-desktop-entries`, `stilra-icons-pixels`/`stilra-icons-themes`, `stilra-os-api`), all with `#![forbid(unsafe_code)]` and `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]` on non-test code across `stilra-panel/main` (`lib.rs` & `main.rs`) and all extracted crates; shrunk `packages/stilra-panel/main` from `18,747` to `4,964` src lines and removed its entry from `tools/scripts/checks/baselines/crate-size-caps` (zero Wave 3 entries remaining); updated `tools/scripts/checks/baselines/vclock-time-allowlist` for all 7 moved panel sources; verified zero regression across crate boundaries via `cargo bench -p stilra-panel --bench hot_paths -- --counters` (`panel/damage_clips_24` `402 ns -> 383 ns` `0` allocs, `dashboard/layout_and_hit` `384 ns` `0` allocs, `dashboard/paint_drawer` `320 µs` `0` allocs, `dashboard/paint_calendar` `121 µs` `0` allocs, `zerotier/lookup_and_height_16` `70.9 ns -> 69.5 ns` `0` allocs, `zerotier/paint_members_16` `113 µs -> 107 µs` `34` allocs, `zerotier/paint_peers_16` `124 µs` `41` allocs) and `CountingAlloc` zero-alloc tests covering damage, dashboard, calendar, ZeroTier lookup, and rail hit/paint (`tests/hot_path_alloc.rs`); re-pinned `nix/lib/audited-hashes.nix`.
  - `[x]` **3C:** `packages/stilra-task-manager/main` (`16,300 -> 4,290`; removed from `crate-size-caps`; extracted `task-core` `829`, `task-metrics` `4,366`, `task-views` `4,370`, and `task-paint` `3,316` in strict acyclic `COMPONENT_TIERS` order; zero-dep typed `Error` enum with `Display`/`Error::source()`/`io::Error` conversions; `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]` on non-test code across all 5 crates; eliminated lock `.unwrap()` panics in `probes.rs` and swallowed `join()` in `nvidia.rs`; wired `stilra_log::StallGuard` on `Sampler::sample`, `Devices::sample`, `nvidia::Query::sample`, and `paint::frame` + structured `stilra_log::warn!` on refresh/control errors; single-pass `io_bytes` (**1.93×** faster: `371 ns -> 192 ns`, 0 allocs), single-pass `parse_memory` (**2.16×** faster: `1.36 µs -> 631 ns`, 0 allocs), reusable `Vec`-backed `parse_cpus_into` (`4 -> 0` allocs), O(1) core-slot fast path in `Dashboard::cpu` (**1.57×** faster: `23.7 µs -> 15.1 µs`), zero-alloc `StackBuf` + inline `Sections` eliminating all per-frame paint heap allocations (`paint/table_frame_80` `33 -> 0` allocs, `paint/graph_frame_60` `18 -> 0` allocs); `CountingAlloc` zero-alloc hot-path tests in `tests/hot_path_alloc.rs`; `nix/lib/audited-hashes.nix` re-pinned)
- `[x]` Re-pin `nix/lib/audited-hashes.nix` for remaining Wave 3 workspace crates.
- `[x]` **Wave 3 Checkpoint:** All 4 Wave 3 components (`stilra-screenshot-editor`, `panel-system`, `stilra-task-manager`, `stilra-panel`) shrunk strictly `<= 5,000` src lines and removed from `crate-size-caps`; before/after microbenches and `CountingAlloc` zero-alloc hot-path tests verified with zero regression; `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]` active on non-test code across all Wave 3 crates; `stilra-dev health`, `cargo clippy --all-targets -- -D warnings`, and Wave 3 unit/integration tests green (`6118ada`, `2a7873b`, `b3a439e`, `8c42f37`, `119b427`).

---

### Wave 4 — `libs/platform/sys-vulkan` (`[x]` DONE, hardware confirmation pending)

- `[x]` **4A (Audit/Benches + 5 Lower Crates):** Audit & optimize Vulkan CPU hot paths, add `CountingAlloc` (`tests/hot_path_alloc.rs`) + `stilra-microbench` (`benches/hot_paths.rs`), and extract 5 `<= 5,000`-line crates with acyclic `SYS_EDGES`: `stilra-sys-vulkan-ffi` (~3.3k), `stilra-sys-vulkan-device` (~3.1k), `stilra-sys-vulkan-memory` (~3.3k), `stilra-sys-vulkan-pipelines` (~2.2k, keeping `libs/platform/sys-vulkan/shaders/` intact for `check-shaders`), `stilra-sys-vulkan-import` (~3.9k). Shrink `libs/platform/sys-vulkan` from 25,005 to ~10k lines, tighten `crate-size-caps`, re-pin `nix/lib/audited-hashes.nix`, prove zero regression via `VK_LOADER_LAYERS_DISABLE='*' cargo test` + benches + `CountingAlloc`.
  - **4A result (dev-profile quick builds, not release):** five crates extracted; `libs/platform/sys-vulkan/src` is `25,005 -> 13,060`, so the ~10k goal is **not** met and the `crate-size-caps` row is `13100`. `src/` lines: ffi `3,237`, device `2,671`, pipelines `2,858`, import `2,343`, memory `2,456`.
  - **Measured, median ns, before → after the optimization (0 allocs after):** result check `8.86 -> 5.38`, allocation ledger churn with 1024 live `235.50 -> 129.61`, NV12 copy regions `77.72 -> 33.37` (1 alloc -> 0), NV12 dma-buf plane setup `1771.93 -> 1600.79` (5 allocs -> 0; p95 `1783.76 -> 1613.66`, worst `1790.79 -> 1616.76`). Extraction kept each (import `32.80`, upload copy region `30.54 -> 30.07`). The fence budget and sync_file export changes showed no difference in a release build (independent review), so no speedup is claimed for them.
  - **Pipelines audit:** `begin`, `submit_waiting`, completion polling, `bind_sets` and `push_fragment` neither allocate nor scan, read from the source only (they need a Vulkan device and were never run). A submit allocates only while GPU wait profiling is on (`ProbeWait::wait_info`), so no code changed. The counters every recorded command feeds, median of two runs, before the extraction (`e741f5bc0`) → after: `76.00`/`72.77 -> 72.21`/`73.80` ns, 0 allocs, within run noise.
  - **For 4B:** removing effects (~2.5k) and hdr (~2.9k) leaves about 7.7k, so the facade needs a further split (`Canvas`/`Uploads` still own most upload, shm and commit code) to reach `<= 5,000`.
  - **Soundness (review fixes):** the holes the reviews found are closed: functions that take raw handles or need an idle GPU are `unsafe fn` with a `# Safety` section or private, handles and function tables are read through getters, swapped-out screen images wait for the device before they drop and stay with their canvas, and render targets take only the two formats that have a pass. `compile_fail` doctests pin several of these; the two device tests for the rest skip without a suitable Vulkan device. This is not a proof that no safe path to undefined behavior is left.
  - **Not verified:** the author VM ran no code on a Vulkan device (its Lavapipe lacks `VK_KHR_external_semaphore_fd`, so device tests skip, and the compositor suite cannot boot). The independent review reported the hooked tests passing on Lavapipe before the soundness fix; they were re-run on Lavapipe after the fix, with 4B merged in, and pass. No `StallGuard` or `stilra-log` was added: `libs/platform` may not depend on `libs/support`.
- `[x]` **4B (2 Upper Crates + Facade `<= 5,000` + Wave 4 Checkpoint):** Extract `stilra-sys-vulkan-effects`, `stilra-sys-vulkan-hdr` and the further splits needed for a `<= 5,000`-line facade with an unchanged public API, remove the `crate-size-caps` row, re-pin `nix/lib/audited-hashes.nix`. *(Requires owner `tty-check` + staging CI GPU/VRAM hardware confirmation.)*
  - **4B result (dev-profile quick builds, not release):** five crates extracted (`resources` < `frame` < `commit`, `effects` < `hdr` < facade). `stilra-dev crate-sizes` after merging the 4A review fixes: facade `2,145` (from `13,030`), resources `1,784`, frame `3,490`, commit `1,423`, effects `2,608`, hdr `4,682`. The facade keeps the public wrapper types; upper crates add methods through extension traits (static dispatch).
  - **Measured, median ns, before → after the optimization → after extraction (0 allocs after):** superseded commit drop `344.7 -> 127.6 -> 127.4`, downscale scissors `831.9 -> 455.9 -> 462.7`, HDR post-capture clips `228.0 -> 19.2 -> 18.1`.
  - **Not verified:** the `sys-vulkan*` tests pass on the VM's Lavapipe (cases needing `/dev/udmabuf`, external copy or DRM modifiers print `skipped`); no GPU hardware, `check-shaders` (no `glslangValidator`) or Nix run. The owner `tty-check` and staging CI are still pending.
  - **Open, pre-existing (not fixed):** safe code can still reach invalid Vulkan use two ways: swapping the `Layer`s of two canvases through their `DerefMut` to `Paint`, and dropping a `Layer` without `finish()` and then calling `uploads.paint()`.

---

### Wave 5 — `stilra-wm` Peripheral Crates (`[ ]` PENDING)

- `[ ]` Two-step audit/optimize -> extract splits (`<= 5,000` lines each) + `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]`:
  - `packages/stilra-wm/session` (`5,024 -> 5,000` — `[x]` `<= 5,000`, audited and hardened in Wave 5; no line headroom left)
  - `packages/stilra-wm/profile-report` (`5,205 -> 4,036` + `wm-profile-memory` `1,213` — `[x]`; `kernel_json` allocations `6,226 -> 128` (dev-profile bench). Release figures from independent review vs `23f3176`: before the `smaps` header-test fix `kernel_json` +10%, `snapshot_json` +9.5%; after it `kernel_json` -3%, `snapshot_json` `8.85 -> 8.60 ms`, `observe` `15.82 -> 12.81 ms`)
  - `packages/stilra-wm/portal-picker` (`8,675 -> 4,346` + `wm-portal-picker-ui` `4,565` — `[x]` split, audited, `CountingAlloc`; `tty-check` pending)
  - `packages/stilra-wm/kms` (`10,707 -> 1,304`; `kms-plan` 4,662, `kms-scanout` 1,911, `kms-heads` 1,599, `kms-timing` 1,496 — `[x]` audited and split. **KMS and pacing behaviour not verified on real hardware:** no `tty-check`, journeys or VM tests ran; owner `tty-check` + staging CI required. Benches: independent review measured `planes/frame_12` in release at ~155 ns before the last split commit and ~176 ns after it; the two `#[inline]` hints that commit added on this path are removed, and a re-measurement puts it back: 175.8 ns before the audit, 175.1 before the split, 198.1 with the hints, 175.5 without, 175.3 at `36afc3c91` (median of 10 shuffled function orders, another cloud VM). CPU planning only.)
  - `packages/stilra-wm/portal` (`11,826 -> 4,623` — `[x]` split into `wm-portal-core`, `wm-portal-capture`, `wm-portal-shortcuts`; *(staging CI journeys and owner `tty-check` pending)*)
  - `packages/stilra-wm/profile` (`32,648 -> 3,550` — `[x]` split into `profile-base` **1,970**, `profile-symbols` **2,502**, `profile-proc` **3,698**, `profile-memory` **4,709**, `profile-frames` **4,298**, `profile-gpu` **2,477**, `profile-stacks` **4,637**, `profile-trace` **3,892**, `profile-report-cli` **1,230**; hot paths audited in `base`, `trace`, `proc` and `memory`. Release medians, measured by the independent reviewer: `proc` details for 16 threads `346/340 µs -> 160/152 µs`, event push `48 -> 21–22 ns`, memory summary `9.3/9.7 ms -> 6.9/7.0 ms`; trace merge and full report show no clear gain. Dev-profile (unoptimized) median/p95/worst, measured by the worker: `proc` details `1.36/1.56/1.63 ms -> 457/494/895 µs` (`2,866 -> 722` allocs), event push `364/391/411 -> 225/232/233 ns` (`1 -> 0` allocs), memory summary `75.5/82.1/110.7 -> 50.2/53.8/54.4 ms` (`253,778 -> 167,742` allocs).)
- `[x]` Re-pin `nix/lib/audited-hashes.nix` for new workspace crates (`check-audited-hashes` passes).
- `[ ]` **Wave 5 Checkpoint:** Before/after benches + `CountingAlloc` + full tests + `stilra-dev health` + independent review + update `docs/roadmap.md` + push. *(KMS/pacing changes require owner `tty-check` + staging CI hardware confirmation.)*

---

### Wave 6+ — `stilra-wm/main` (`130,542 -> <= 5,000` per crate, `[~]` size goal met, ledger empty)

Each step keeps the two-step audit/optimize -> extract rule: zero `dyn` on hot paths, before/after benches + `CountingAlloc`, `nix/lib/audited-hashes.nix` re-pin, independent review, checkpoint push. **Compare a split under `--profile release`:** `bench-fast` has LTO off, so it shows call costs the shipped binary does not have. A release link of `stilra-wm` can exceed the cloud VM's memory; use `cargo bench -j1`.

- `[x]` **6A:** state-free test client and clock → `wm-testkit` (`packages/stilra-wm/testkit`); the rest of the harness moved in 6.5.
- `[x]` **6.0:** trace payload types → `wm-trace-model` (`packages/stilra-wm/trace-model`, 303 `src/` lines; `wm/main` `130,817 -> 130,542`). It depends on `wm-kms-scanout`, not `wm-kms`: `check-crates` refuses the latter. Release pushes of five events, before -> after, median/p95/worst: tracing off `18.3/20.1/21.3 -> 18.6/20.9/21.8 ns`, on `166.5/186.6/205.5 -> 160.3/177.2/188.0 ns`; no allocations. Independent review approved after the fact.
- The old slice order 6B commit → 6C backend → 6D handlers → 6E render → 6F state is **withdrawn**: it is not buildable.

#### What the code says

- `src/` is 130,542 lines: 89,502 product, 5,479 in `testing/`, 35,561 unit tests and test support.
- About 70k product lines name `State`, across roughly 300 `impl State` blocks (measured at `c97a6d0`). Inherent impls cannot leave the type's crate, so no directory can move while `State` stays on top.
- The modules call each other in both directions (`render` ↔ `commit` ↔ `backend` ↔ `handlers` ↔ `input` ↔ `state`).
- **Dispatch impls.** Macros expand to about 170 `Dispatch` and 64 `GlobalDispatch` impls for `State`. Far more than 140 use foreign user data (`()` alone is about 150; also `WlSurface`, `u32`, `String`, `Mutex<..>`, `Option<..>`, tuples, `wm_buffer` types). Once `State` is foreign, each is `E0117`.
- **`State` owns far more than `state/`.** The types reachable from the fields of `State` and `Surface` are at least 313 local types, 2,534 lines of definitions, spread over 167 files that hold 32,029 lines (text-based lower bound). All of them, with any inherent impl that stays inherent, must be in `wm-state` or below. This includes `Capture`, `Consent`, `ShellState`, `Panel`, `Selection`, `InputMethod`, `Views`, `FrameCallbacks`, `Feedback`, `Backdrop`, `hdr_surface::Image`, `Drag`, `LayerLayout`, `Diagnostics`, `SurfaceLog`, `SurfaceColor`, `SurfaceScale`, `CursorPixels` and KMS scanout, buffer and cursor types. `Trace`, `Output`, `Damage` and `Programs` already live in lower crates. Regenerate the closure before 6.2; do not work from this list.

So the order is: cut in place → move the data down → move `State` down → peel behaviour off bottom-up.

#### Rules that break the cycles

1. **`State` sits below behaviour.** `wm-state` holds `State`, `Surface`, `SurfaceImage` and the renderer slice (`render/renderer.rs`). Fields and helpers become `pub`. Its field types live in the model crates under it.
2. **Behaviour leaves as free functions or extension traits** (`pub trait CommitState`, `impl CommitState for State`). Both are orphan-legal and statically dispatched; mark hot ones `#[inline]`. The same applies to the `impl Surface`, `impl Renderer`, `impl Head` and `impl Session` blocks outside the owning crate.
   - **One indirect call up:** focus changes and capture stops ask for an arrange through `State::arranger`, fn pointers `State::new` requires. Arrange is the core of the module cycle and a generic hook would spread along the motion path; these sites are cold and run a full arrange anyway.
3. **Wayland user data needs local wrapper types.** `impl Dispatch<I, D> for State` above `wm-state` is legal only when `D` is a type of that crate. A generic wrapper from a lower crate is still foreign, so each crate declares its own (a macro may generate them). Every `data_init.init` and every `.data::<D>()` lookup (about 200 lines in `main`) must be in the crate that declares `D` or above it. Data read from below, such as `wl_buffer`'s, takes its impl down to the lowest reader.
4. **Pending-state marking must not look types up.** `handlers/pending.rs:56-65` finds the surface with `object.data::<WlSurface>()` and siblings. After wrapping, a stale lookup returns `None` and the callback-only fast path silently drops client state. A low crate cannot name wrappers declared above it either. Replace the lookups with a trait (`BoundSurface`) that `note` requires of the request's user data, so an unclassified type fails to compile. Change `pending.rs`, `pending/tests.rs` and the wrappers **in the same commit**.
5. **`pending.rs`, the request and global macros and `security_context::unrestricted` go in a low crate** (`wm-dispatch-base`, above `wm-state`, below every handler crate). The macros then use `$crate` paths.
6. **Cut an upward call** with the first of these that fits: (a) move the callee down when it only touches `State` fields; (b) return an outcome, or set a flag the caller above drains; (c) a generic hook, `fn apply<H: CommitHooks>(state: &mut State)`. (c) only works when a crate that can name `H` calls the entry point. A `Dispatch` impl in a middle crate can stay generic when its user data carries the hook type (`impl<H: Hooks> Dispatch<WlSurface, SurfaceData<H>> for State`; the crate that creates the object names `H`). Without such a slot, use (a) or (b), or move the impl up. No `dyn`, no function-pointer tables on hot paths.
7. **The hard upward call is a recursion.** `commit/dmabuf/fence/ready.rs:258` (`apply_queued_commit`) calls `apply_commit`, which reaches back into dma-buf code. Move the drain loop (`drain_commits`, `apply_ready_tree`, `apply_queued_commit`) up into `wm-commit` and check its callers. Returning the commit to apply is not enough: everything from `ready.rs:260` runs after `apply_commit`.
8. **A dynamic call on the frame path becomes generic or an enum first**, so the split does not put it across a crate boundary (6.1a did the KMS scanout `Device` and the shm present path).
9. **Product code must not call the harness:** `testing/` leaves last. A test switch product code reads lives below it (6.1a moved the three there were).
10. **Other foreign traits:** `impl XwmHost for State` (`xwayland/host.rs`) becomes a local newtype `XwmState<'a>(&'a mut State)`.

#### Ordered steps

Each crate is `packages/stilra-wm/<name without wm->`. Steps in one group touch different source files and may run in parallel. Every step also edits the shared files (root `Cargo.toml`, `Cargo.lock`, `COMPONENT_TIERS`, `audited-hashes.nix`, `crate-size-caps`, the workflow package lists, the crate's `[profile.dev.package.X] opt-level = 1` entry in the root `Cargo.toml`, `stilra-wm`'s `Cargo.toml`, `lib.rs` and `mod.rs` lines): one integrator merges a group and re-pins once.

- `[x]` **6.1 Cut in place (still one crate, so every commit compiles).** Proven by the later steps: the crates below compile above `wm-state` without calling up into `wm/main`.
  - `[x]` 6.1a: the notice banner (`session/notice`) and the backend time scale (`state/time_scale`) sit in the `wm-ops-base` set with the recorder half of `profile/`; rules 8 and 9. Release median/p95/worst, before → after: shm present path `4.9/6.6/12.1 -> 3.4/4.5/9.0 ns`; fake-device scanout `197/274/555 -> 201/308/628 ns` (run noise; no GPU). Independent review approved.
  - `[x]` 6.1b: user-data wrappers (`user_data::Data`, handler-declared types) and `pending::BoundSurface` (rules 3–4). Rule 5's move to `wm-dispatch-base` is part of 6.3.
  - 6.1c (parallel): remaining orphan fixes (inherent impls), one worker each for `handlers/`, `commit/`, `render/`, `xwayland/`.
    - The `impl State`/`impl Surface` blocks of the O0, O1, O2, `wm-window` and `wm-lifecycle` file sets are extension traits, imported by name where used. Their declarations leave `wm/main` above its size cap until those clusters are extracted.
  - 6.1d: remove the upward calls, lowest crate first (rules 6 and 7). Workers may run in parallel when neither the source nor the destination files overlap.
- `[x]` **6.2 Model crates** (all exist under `packages/stilra-wm/*-model`; the notes below record the state at each part), in this order; each takes the pure files and the type definitions of the `State` closure. So far `wm-view-model`, `wm-surface-model` and `wm-capture-model` hold only files that name nothing above them; the type definitions wait on the 6.1c/6.1d cuts. `wm-commit-model` holds the release queues, fence wakes, timing, hint, representation, direct-lease, subsurface and explicit-sync values; it is not complete (below).
  - 6.2a: `wm-commit-model` (`ShmState`, `BufferSync`, `WarmPools`, `Release`, `ReadbackRetry`, `DirectPresent`, timing, hints, representation and subsurface types, `syncobj::SurfaceSync`, fence `Pending`) and `wm-gpu-model` (GPU `Renderer` and its caches, imports and holds).
  - **Finding (6.2a):** `check-crates` refuses a `wm-*` library that depends on `stilra-sys-vulkan`, because only that crate has an `-api` sibling. No check changes: libraries depend on the sub-crates that define the types (`stilra-sys-vulkan-device` for `Device`, `-import` for `HostBuffer` and `Copy`, `-frame` for the inner canvas). The public `Canvas` was a wrapper in the facade; it has since moved (next bullet), so `ShmState` and `wm-gpu-model` name it from `stilra-sys-vulkan-canvas`. `fence/coalesce` and the queued `Commit` wait for the renderer slice.
  - **Done (6.2a canvas move):** the public `Canvas`, `Paint`, `Uploads`, handles, renderer trait impls and their vocabulary moved unchanged from `stilra-sys-vulkan` `vk/` into `stilra-sys-vulkan-canvas` (no `-api` sibling). The facade re-exports it as `vk`, so final programs keep their paths; `wm-*` libraries depend on `stilra-sys-vulkan-canvas` directly. No generics or `dyn` were added.
  - **Done (6.2a `wm-gpu-model`):** the shm holds, their udmabuf imports, `sim` and the panel partition scratch. The `Renderer` and `State` entry points stay in `main/src/render/gpu/shm_holds.rs`; the purge and deadline calls take the shown surfaces as a closure instead of `State`. `render/gpu/view` stays for the renderer slice: `View` holds the `cursor::Sprite` that draws through `Renderer`, and the rest of the file is `impl Renderer`. The shm-route failure counter moved to `wm-profile-report-api`, since a library may not depend on a crate with an `-api` sibling.
  - 6.2b: `wm-scanout-model` (the closure's KMS types), `wm-view-model`, `wm-capture-model`, `wm-surface-model`, `wm-seat-model`, `wm-shell-model` (done: `ShellState`, `Panel`, `Selection`, `InputMethod`, `Popup` with `Positioner`). Their order among themselves is set by the closure, not assumed.
  - 6.2c: the renderer slice. **Done:** both `Renderer` records and the animation records are in `wm-state`. `BlurCaches`, `Propagation`, `NativeImages`, `Retention`, the GPU `Overview` and dma-buf `Imports` are defined in `wm-gpu-model`. Their behaviour (`render/animation*`, `render/overview*`, `render/gpu/{propagation,retention,overview,dmabuf,hdr,effects/caches}`) is still in `wm/main`.
- `[x]` **6.3 `wm-state` (serial; all other Wave 6 work waits).** `packages/stilra-wm/state` and `dispatch-base` hold them. `State`, `Surface`, `state/surface/`, id index, parents and geometry. Then `wm-dispatch-base`.
  - **Done (prerequisite):** `State::model` is `focus::Desktop`, and `check-crates` refuses a library's normal dependency on `wm-core` (it has an API sibling). The focus model, with `Desktop` and `TileDrop`, moved unchanged into `wm-desktop-model`, which `wm-core` re-exports. Libraries depend on it directly.
  Each type the fields of `State` name had to live in a library crate first, with its records split from its behaviour.
  - **Done (prerequisite):** no inherent `impl State` or `impl Surface` block is left outside `src/state/`; each is an extension trait imported by name. `wm/main` grew to `117,784` lines, cap `115,108`.
  - **Done (first `wm-state` part):** `Surface`, its parent and id indexes, `Scratch` and `Outline` are in the new `wm-state` crate. `State`, the renderer slice and `Animations` were still in `wm/main` (`117,103` lines).
  - **Done (`State` moved):** `State`, both `Renderer` records and the animation records are in `wm-state`, with the `wl_buffer` dispatch whose data is read below it; `wm/main` adds behaviour through extension traits (`115,718` lines, cap `115,108`). A capture frame carries its own answered flags, so user data is wrapped like the rest.
  - **Done (first O0 part):** `wm-ops-base` holds files that depended on nothing else in `wm/main` (frame diagnostics, mapping, storage and surface tracing, idle blanking and veil, logind, notice banner, socket). `wm/main` is `114,749` lines, under its `115,108` cap.
  - **Done (first O1 part):** `wm-anim` holds the dock peek, the tiling drop zone and its painting. The other O1 files still call up into `wm/main`. Cap lowered to `114,400`.
  - **Done (first `wm-commit-dmabuf` part):** held buffers, their release, explicit-sync release points and scanout feedback. Acquire, import and fence files still call up into `wm/main`.
  - **Done (second part):** the commit entry (`commit`), sampled surface storage, sampling mode and renderer damage. The import itself (`sampled/import`) waits in `wm/main`: it takes the concrete Vulkan canvas, which a `wm-*` library cannot depend on yet.
  - **Done (first `wm-commit-shm` part):** SHM warm-page release, commit digests, settled frames and renderer holds. The commit, lazy and scaled paths still wait in `wm/main`.
  - **Done (first `wm-window` part):** `State` construction, surface outputs, output placement, explicit sync with acquire fences, the overview scene, corner detection, companions and the portal client. `output_id` and `client_point` stay with the handlers that declare their user data. Cap lowered to `110,500`.
  - **Done (`wm-idle`):** idle evaluation, stages, power supply events and the battery reading. `stages` no longer reads handler user data: `IdleState::power_objects` holds each output id. The screensaver dispatch, the output-power handler and the compositor-fixture tests stay in `wm/main`.
  - **Done (State-light leaves):** the connector watch moved to `wm-kms`, the exit chords and empty evdev batches to `wm-input`, the `Record` handoff test to `wm-scanout-model`, X11 key routing to `wm-links` and the headless stress dump to `wm-render`. `xwayland/finish` stays in `wm/main` (it calls key delivery there).
  - **Done (`wm-render`):** presentation, views and visibility, frame callbacks, window animations and the overview, with the lock, cursor and output contracts they call and the GPU view images.
  - **Done (`wm-commit-pixels`):** dma-buf import and lease, shm copies, lazy content, resampling, corner detection and the HDR import of a new buffer; arrange configures and surface target scale moved down into `wm-commit-intake`.
  - **Done (`wm-testbed`, first part):** a bare-`State` fixture without the protocol globals, a dev-dependency only. The first tests that need nothing more moved beside `wm-commit-pixels` and `wm-render`.
  - **Done (first `wm-commit` part):** color, color representation, viewport damage and content hints. Apply, damage, subsurface and timing files still call up into `wm/main`. Cap lowered to `113,700`.
  - **Done (first `wm-focus` part):** subsurface, popup and drag-icon placement, subsurface tree layout, the pointer hit test and modal blocking. Their compositor-harness tests stay in `wm/main`. Focus, ownership and pointer routing still wait there. Cap lowered to `111,000`.
  - **6.1d, O0 (in progress):** field-only helpers moved into `wm-state`; `follow_cursor_scale` and `drop_on_output` left the O0 files. Output scale and size, autostart and the screenshot launcher are orchestration and are reassigned to `wm-window`; the loop glue in `session.rs` stays in the `stilra-wm` root. `output_size` still calls up into the desktop-protocol and lock handlers. The motion and pixel-scaling probes are now in `wm-ops-base`.
  - **6.1d, O1, O2, O4 and O5:** merged. Closing the overview from a card sync now routes the pointer after the draw (tested through a drawn frame). No release or dev-profile benchmark of the merged cuts yet.
  - **Done (first `wm-profile-glue` part):** surface memory gauges, session metadata and the timed-recording command check. `profile/evidence.rs` still reads timer tokens from across `wm/main`. Cap lowered to `113,000`.
  - **Done (M3, profile code):** the control socket (generic over a `Host` trait), capture requests, the client and surface identities, the memory gauge walk and the issue-report facts and hotkey are in `wm-profile-glue`; the log-startup lines and greeter dump protection in `wm-ops-base`. `wm/main` keeps dumps, memory checkpoints, `profiler.json` and the recording start (they call `wm-profile-report`, which has an `-api` crate, so only the composition root links it), the settings bisect, the report writer over `wm-session` and the sampling allocator.
  - **Done (N1, output cycle):** hotplug, scaling, sizing, relayout and the `output` blocks are in `wm-dispatch-base` (`output_cycle`), generic over an `OutputEffects` trait for the five calls back into `wm/main`; the per-output HDR switches are in `wm-color-ops`. `wm/main` keeps that trait's impl, thin call wrappers and the compositor fixture tests.
  - **Done (D, report writers):** dumps, memory checkpoints, `profiler.json` and the recording start are in `wm-profile-report` (`compositor`). M3 left them behind because only the composition root may link that crate; moving them into it, with its tier now above `wm-profile-glue`, needs no new edge. `wm/main` keeps the settings bisect, the issue report over `wm-session` and the sampling allocator. Cap lowered to `64,239`.
  - **Done (first `wm-scene` part):** effect geometry, capture exclusions and underlay, the desktop fill and the SDR shadow mirroring of HDR surfaces. Frame callbacks, views and damage still wait in `wm/main`. Cap lowered to `110,900`.
  - **Done (first `wm-gpu-paint` and `wm-commit-intake` parts):** banner, colour tables, pinned uploads, primitives, HDR foregrounds, scanout helpers, cursor surfaces, sampled dma-bufs, lazy uploads, downscale snapshots and share indicator colours. Their compositor-harness tests stay in `wm/main`.
  - **Done (second `wm-gpu-paint` and `wm-commit-intake` parts, after `wm-render`):** veil display, fake cursor and the SDR hardware switch.
  - **Done (`wm-compose`):** plane scene, mirror painting, backdrop damage propagation, GPU targets and audit, ghosts and pointer-follow focus. Their compositor-harness tests stay in `wm/main`.
  - **Done (`wm-hdr` and more leaves):** HDR shadow planning and GPU shadows are in `wm-hdr`, panel capture and notification holds in `wm-links`, renderer callback retirement in `wm-gpu-paint` (the caller passes the output id lookup). `output_id` and `user_data` stay: the lookup reads data declared by the output global in `wm/main`, and each crate declares its own wrappers. Their compositor-harness tests stay in `wm/main`.
  - **Done (first tests to their owners):** tests that need no `State` or harness moved, names unchanged, from `wm/main` into the crates that own the code. `quiet_pools_are_unmapped_one_sweep_after_their_last_read` stays: the shared-memory CI step and `agent-guest shm` run it by name in `stilra-wm`.
  - **Done (more tests to their owners):** compositor-free tests of the blur cache, occlusion, DMA-BUF shadows, renderer recovery, PQ readback and the SHM, scaling, corner-key and digest commit paths are in `wm-gpu-scene`, `wm-gpu-frame` and `wm-commit-apply`, names unchanged. The headless Vulkan helper is `wm_testbed::vulkan`.
  - **Done (`wm-color-ops` and `wm-capture-ops`):** output colour orchestration, capture sessions, pacing, consent and share state, autostart, closing-window pictures and surface scale. Portal readiness is an `Arc<Bind>` held in `Share::binds` beside the object, because a lower crate cannot name the user data `wm/main` declares; the consent dispatch moved with its user data. The other share handlers and the compositor-harness tests stay in `wm/main`.
  - **Done (`wm-dispatch-base`):** pending-state marking, the dispatch macros, the security-context listeners with `unrestricted`, and the `wl_output` globals with `output_id` (`OutputGlobal` is their user data). The macros name the expanding crate's `Data`, declared with `user_data!()`; `BoundSurface<Data<()>>` lets each crate classify foreign types. The panel's capture batch is `wm_links::panel_batch`; its Stop and Revoke requests stay with their dispatch. Their compositor tests stay in `wm/main`.
  - **Done (`wm-input-base`):** pointer delivery, motion coalescing, confinement and grabs, layer-shell placement, X button forwarding and the tile drop preview. Their whole-compositor tests stay in main.
  - **Done (`wm-proto-base`):** cursor shape, tablet, pointer gestures, input lock protocols, idle inhibit and notify, system bell, DRM lease, output power, toplevel icon, the Xwayland shell global, the panel helper modules, `trust` and the launch notice. Whole-compositor tests stay in main and reach the crate through `unit-tests` helpers.
  - **Done (`wm-gpu-scene`):** the GPU scene, effects, HDR scene, occlusion, overview, retention, lazy upload and dma-buf shadows. Their compositor-harness tests stay in `wm/main`.
  - **Done (`wm-gpu-frame`):** composing, the frame loop, dma-buf imports, direct scanout, plane leases, device loss and renderer fallback. Their compositor-harness tests stay in `wm/main`.
  - **Done (`backend/kms` cycle cuts):** the 40-file cycle is now cycles of 2,905, 2,223 and 381 lines (module paths; method calls not counted). `FlipMode` moved to `wm-scanout-model`; the evdev token base, the power uevent check, console start and dispatch, the resume token and the display `Session` each moved below or beside their users. A second pass removed every path back through `backend/kms.rs`: the layers are KMS (3,637 lines without unit-test files), display (4,536) and loop (1,487), with no upward module path and no inherent impl above its type's layer. The crate-size guard counts test files too (1,962, 567 and 500 more lines), so KMS and display must place some tests elsewhere, or split again, when they become crates.
  - **Done (input cycle cuts):** the 29-file, 5,122-line cycle over shell, selection, window management, drag and keys is gone; the largest group left there is drag and drop with touch (780 lines, 1,241 with trait impls). The button handler of a window drag sits with pointer button dispatch, above drag and drop, `arrange` moves focus through `ArrangeHooks::change_focus`, `KeyDispatch` is in `wm-input`.
  - **Done (drag and drop cycle cuts):** no cycle is left between `dnd`, `dnd_grab`, `dnd_offer`, `toplevel_drag` and touch, trait impls included: `finish_drag` is in `dnd`, and the drag cursor and attached-toplevel lookup are in `dnd_contract`.
  - **Done (`wm-backend-kms`):** the KMS layer (`Head`, cursor, draw, pacing, timing, vblank, power, scanout; 4,821 lines with its tests) is its own crate under `packages/stilra-wm/backend-kms`. It also holds the logind devices, routed devices and the monitor state below the display session, which ends the display layer's module cycle. One more cut: client events are flushed by `flush_client_events` in it. Tests that need the whole compositor stay in `wm/main/tests/unit/backend/kms/tests`. The display and loop layers still depend on traits in `wm/main`.
  - **Done (`wm-backend-display`):** the monitors, DRM flip events, startup planes and greeter handoff are their own crate under `packages/stilra-wm/backend-display`. `Display` holds the monitors; `Session` in `wm/main` adds the seat and derefs to it. The HDR switch, `hdr = auto` and startup followed (generic over anything that derefs to `Display`).
  - **Done (`wm-backend-loop`):** the seat's input devices, VT keys, `Session`, pause, resume and hotplug. Key and pointer delivery arrive statically through `SeatHost`. The headless backend, the fake clock and the console dispatch followed. `backend/mod` and `output::effects` (the root's hooks) stay in `wm/main`.
  - **Done (`wm-commit-apply`, second part):** the deferred commit queue (`drain`), subsurface trees and timed commits, generic over `CommitHooks`; `wm/main` keeps the hooks. Config reading and startup loading are in `wm-boot`. Applying a config, `session.rs`, `run/`, `ctl/` and the settings bisect stay in `wm/main`.
  - **Done (`wm-lifecycle`, surface requests):** `wl_compositor`, `wl_surface` and the subsurface requests, with `hooks::WindowManager` as the commit hooks. They sit above `wm-window-ops`, which depends on `wm-commit-apply`.
  - **Done (`wm-dispatch-base`):** pending-state marking, the dispatch macros, the security-context listeners with `unrestricted`, and the `wl_output` globals with `output_id` (`OutputGlobal` is their user data). The macros name the expanding crate's `Data`, declared with `user_data!()`; `BoundSurface<Data<()>>` lets each crate classify foreign types. The panel's capture batch is `wm_links::panel_batch`; its Stop and Revoke requests stay with their dispatch. Their compositor tests stay in `wm/main`.
  - **Done (`wm-surface-proto`):** the surface protocol handlers except `compositor` and `subcompositor` (they call main's subsurface, lifecycle and seat traits), `wl_shm`, `wl_region` and the deferred dma-buf fence path, which takes the scanout retain rule as a static hook. Their compositor-harness tests stay in `wm/main`.
  - **Done (`wm-boot`):** the command line (`args`) and `CAP_SYS_NICE` handling (`privilege`), unchanged. `backend/mod` stays: it drives the compositor's KMS session and headless backend. `render/gpu/{ghost,propagation/reference}` hold only test code.
  - **Done (`wm-selection`, first part):** data control (with `ext_data_control` and `wlr_data_control`), the primary selection, data sources and clipboard offers, and clipboard upkeep. `data_device` and drag and drop stay until their cycle is cut. HDR content visibility moved to `wm-hdr`.
  - **Done (`wm-boot`, second part):** the wait for a display and the startup deadline (`startup`). `Startup`, which holds the compositor's KMS devices, later moved to `wm-backend-display`. The test harness then moved to `wm-journey` (`testing`): `wm/main/src` was then `4,859` lines and its `crate-size-caps` entry is gone.
- `[x]` **6.4 Behaviour crates, bottom-up.** `wm/main/src` keeps the 6.6 set, composition code (`session.rs`, `input/host.rs`, `profile/bisect.rs`, `backend/mod.rs`, the output and commit hooks) and small forwarding modules (under `5,000` lines). The split differs from the plan below: there is no `wm-scene-color`, `wm-scanout`, `wm-gpu-effects`, `wm-gpu-imports`, `wm-seat`, `wm-seat-proto`, `wm-backend-core`, `wm-input-route`, `wm-desktop-proto` or `wm-lock` crate. A group starts when the group before it has merged; crates in one group may run in parallel only when neither calls the other. O3 and O9 call both ways: cut those cycles first, then extract. O6, O8, O12 and O14 have one-way calls: extract each of these serially, callee first.
  - O0 `wm-ops-base` · O1 `wm-anim` · O2 `wm-scene`
  - O3 `wm-scene-color` + `wm-scanout`
  - O4 `wm-commit-dmabuf` · O5 `wm-commit-shm`
  - O6 `wm-gpu-effects` + `wm-commit` + `wm-profile-glue`
  - O7 `wm-gpu-imports` + `wm-capture-ops`
  - O8 `wm-gpu-frame` + `wm-capture-window` + `wm-focus`
  - O9 `wm-window` + `wm-seat`
  - O10 `wm-selection` · O11 `wm-shell-proto`
  - O12 `wm-lifecycle` + `wm-input-route`
  - O13 `wm-desktop-proto`
  - O14 `wm-lock` + `wm-capture-proto`
  - `wm-surface-proto` and `wm-seat-proto` (the `Dispatch` halves of the two model rows) sit above `wm-state` and `wm-dispatch-base`; the upward-call list sets their group.
  - **Done (state-free parts, no new crate):** `wm/main` `119,418 -> 117,423`, above its `115,108` cap at that point (under it since the `wm-ops-base` part). `key_state` and the `/dev/input` watch are in `wm-input`; the blob owner, the live-link reuse check and the CRTC stop in `wm-kms-scanout`; the monitor pauses in `wm-kms-heads`; the resume wait in `wm-kms-timing`; the colour restore in `wm-scanout-model`. The release comparison against `2bfc343c` is recorded below.
  - Backend, serial: `wm-backend-core` (`Head`, `Session` and their files) → `wm-backend-kms` → `wm-backend-display` → `wm-backend-loop`. `Head` and `Session` cannot be a bottom crate: their fields name types from across the compositor and about 30 files add inherent impls, which become traits or free functions. (Not named `wm-kms-head`: `wm-kms-heads` exists.)
  - *(Hardware `tty-check` after O3, O8 and the backend.)*
- `[x]` **6.5 Harness.** `testing/` is `wm-journey`'s `testing` module, the crate that already hosts it for app journeys; its cases are in `main/tests/unit/testing/`. `stilra-wm` re-exports what they use as `wm::internals` under the `testing` feature. (A separate `wm-harness` crate would have made every `-api` dependency of `stilra-wm` a finding.)
- `[x]` **6.6 Root and ledger.** `stilra-wm` keeps the entry, `run/`, `ctl/`, config application, `bin/` and the test-control handlers. Its `crate-size-caps` entry is removed and the ledger is empty; with the pure re-export files deleted, `wm/main/src` is `4,457` lines.

**Still open after the size goal:**

- Journeys on real-hardware paths.
- KMS and dma-buf timings.
- The `xwayland_buttons` journey flake: it failed once in a 124-journey run and passed in two reruns of the Xwayland set; its cause is unknown.
- Release comparison `2bfc343c` → `36afc3c91` (cloud VM, fat LTO, same bench code, interleaved): no slowdown found. p50/p95: motion event 950/1,007 → 959/1,004 ns; release 10 surfaces 6.37/10.28 → 6.37/10.80 µs, 50 surfaces 4.22/5.57 → 4.30/5.99 ms; pinned upload 0.579/0.690 → 0.573/0.662 ms; window open 129.1/148.7 → 129.9/154.0 ms; start p50 93.6 → 89.7 ms. Differences are within two copies of one binary where checked; p95 is mostly VM noise, and nothing counts as a speedup. Left out: workspace switch (two draw modes on both sides). Not measured: real GPU, KMS, present, scanout, dma-buf, Xwayland; animation ran on lavapipe. Later changes are not covered.
- The hardware `tty-check` after O3, O8 and the backend (step 6.4); no result is recorded.

**Tests move with every step.** A test needing only its crate goes to that crate's `tests/`; one needing the whole compositor goes to `packages/stilra-wm/main/tests/unit/`. Neither counts toward `src/`, and both need `pub` seams. Each new crate forwards the `testing` and `unit-tests` features, and its test binaries are added to the workflow lists.

#### Unsure — check before relying on these

- **The upward-call list below misses trait calls, function values and type references** (see its first paragraph). Regenerate it from MIR, not from `cargo check` errors: `RUSTC_BOOTSTRAP=1 cargo rustc -p stilra-wm --lib --profile check -- --cap-lints allow -Ztrim-diagnostic-paths=no -Zmir-include-spans=on --emit=mir=FILE`, then map each call's source files to crates.
- The **file table is pre-closure**: it assigns whole files. Moving the 2,534 definition lines and their impls down will change most rows. Re-measure after 6.1; any crate over 5,000 lines splits again.
- `wm-state`'s 936 lines are only today's `state/` files plus the renderer slice, not the size of the finished crate.
- The effect of a deep crate chain on build time is unmeasured. `wm-state` changes rebuild everything above it.
- The test harness is the `testing` module of `wm-journey`, above `stilra-wm` and never in the product; `stilra-wm` opens what it needs as `wm::internals`.

#### Crates, files and sizes

Lines are `wc -l` of product files under `packages/stilra-wm/main/src`. `{a,b}` lists `a.rs` and `b.rs`. Model crates take only files that neither name `State` or `Surface` in code nor implement `Dispatch`/`GlobalDispatch` for `State`, plus the type definitions of step 6.2. The `requests!` and `global!` macros expand to such impls, so those files are in the `-proto` rows, above `wm-state` and `wm-dispatch-base`; only their types go to the model crates.

| Crate | Lines | Files |
| --- | ---: | --- |
| `wm-backend-core` | 2,955 (measured with `damage_clips`, since moved to `wm-scanout-model`) | `backend/kms/{blobs,connectors,diagnostics,dumb_gauge,hdr_metadata,head,key_state,restore,seat,startup,target}`, `backend/kms/buffer/neutral`, `backend/kms/cursor/flip`, `backend/kms/dispatch/{chord,noop}`, `backend/kms/draw/reuse`, `backend/kms/fake_clock/sim_gpu`, `backend/kms/handoff/neutral`, `backend/kms/hotplug/nodes`, `backend/kms/monitors/{lid,rest,stop}`, `backend/kms/resume/{left,wait}`, `backend/kms/scanout/dumb_idle`, `scanout/{import,refusal}`, `scanout/composed/adapt` |
| `wm-view-model` | 1,867 | `output`, `config/{overlay,overlays,source,style}`, `output/{displays,hdr,scale}`, `render/{animation,hdr_icc,hdr_white,output_icc,output_kernel,parallel,planes}`, `render/animation/path`, `render/animation/login/report/note`, `render/animation/session/presentation`, `render/direct/scanout`, `render/hdr_surface/{coverage,mirror}` |
| `wm-commit-model` | 1,486 | done: `direct`, `fallback`, `gate`, `hints`, `readback`, `release`, `representation`, `sampling`, `placement_error`, `subsurface`, `sync`, `syncobj`, `timing`, `warm`, `shm_state`, `copier`, `copier/selection`, `feedback` (the linux-dmabuf table and surface objects); left: `commit/dmabuf/fence/coalesce` |
| `wm-gpu-model` | 2512 | done: holds, imports, failure, miss, recording, sim, panel; left for the renderer slice: `render/gpu/view` |
| `wm-capture-model` | 1,633 | `capture/{handoff,main_copy,mod,session,stream,trace}`, `capture/consent/pending`, `capture/pace/copy/{complete,picture}`, `capture/share/shortcuts/policy`, `capture/stream/negotiate`, `handlers/capture/mod`, `handlers/desktop/mod`, `handlers/output/mod` |
| `wm-surface-model` | 163 | `handlers/shell/mod`, `handlers/shell/toplevel_icon/pixels`, `handlers/shell/xdg_foreign/registry`, `handlers/surface/mod` |
| `wm-seat-model` | 543 | `xwayland`, `handlers/seat/mod`, `handlers/selection/{mimes,mod}`, `handlers/session/mod`, `handlers/session/session_lock/key_privacy`, `input/{input_devices,seat}`, `input/pointer/state`, `session/{idle,state}`, `xwayland/peer` |
| `wm-shell-model` | 1663 | type definitions from `handlers/{shell,selection,desktop}`, `handlers/seat/input_method` and `handlers/session/security_context`; lines are the crate's own `src/` |
| `wm-state` | 936 | `state`, `render/renderer`, `state/{geometry,id_index,parents,pixel_storage,surface}`, `state/parents/nesting`, `state/surface/{frames,image,look,roles}` |
| `wm-ops-base` | 2,544 | `{diagnostics,trace}`, `diagnostics/{frames,mapping}`, `output/outputs`, `profile/{motion,pixels,storage,surfaces}`, `session/{notice,socket,spawn}`, `session/idle/{blank,evaluate,logind,screensaver,stages,supply,veil}`, `state/{access,init,surface_outputs,surface_scale,time_scale}` |
| `wm-anim` | 3,918 | `render/{overview,tile_preview}`, `render/animation/{advance,ghost,hooks,indicator,login,peek,preview,session,workspace_swipe}`, `render/animation/hooks/close`, `render/animation/login/report`, `render/overview/{chrome,input,scene}` |
| `wm-scene` | 2,910 | `render/{animated,damage,entry,fill,frame_callbacks,pad,presentation,sprite,views,visibility}`, `render/effects/{animated,mod}`, `render/frame_callbacks/{occlusion,overdue}`, `render/planes/scene`, `render/views/frame`, `window_management/arrange/configure` |
| `wm-scene-color` | 3,266 | `render/{color_control,corner_key,hdr_surface,night_light,outline,output_color,sdr_hardware,sdr_output}`, `render/hdr_surface/{foreground,gpu,paths,pixels}`, `render/hdr_surface/paths/shadows`, `render/night_light/fade`, `render/{brightness_white,white_ease}` |
| `wm-scanout` | 1,985 | `backend/kms/scanout`, `backend/kms/scanout/{retirement,session}`, `scanout`, `scanout/{composed,fake_cursor,show,trace}`, `scanout/composed/fake`, `render/{direct,direct_source,plane_lease}` |
| `wm-commit-dmabuf` | 3,219 | `commit/{dmabuf,syncobj}`, `commit/dmabuf/{commit,fence,half,held,import,lease,release,scanout,yuv}`, `commit/dmabuf/fence/{acquire,ready}`, `commit/dmabuf/lease/recovery`, `commit/syncobj/{acquire,release}` |
| `wm-commit-shm` | 3,290 | `commit/{fast,lazy,lazy_leave,scaled,shm,shm_copy,shm_gpu,shm_restore,shm_warm}`, `commit/fast/digest`, `commit/scaled/{crop,downscale,gpu,rescale,snapshot,texture}`, `commit/shm_copy/pixel_copy` |
| `wm-gpu-effects` | 3,326 | `render/gpu/{capture,effects,ghost,hdr,hdr_direct,hdr_scene,occlusion,overview,propagation,retention,underlay}`, `render/gpu/effects/caches`, `render/gpu/hdr/mixed`, `render/gpu/overview/cards`, `render/gpu/propagation/reference`, `render/gpu/retention/snapshot` |
| `wm-gpu-imports` | 2,803 | `render/gpu/{audit,banner,color,cursor,display,dmabuf,dump,fallback,lazy,lost,offscreen,options}`, `render/gpu/dmabuf/{color,placement,pq_read,retention,shadow,stale}`, `render/gpu/shm_holds`, `render/gpu/emulated` |
| `wm-gpu-frame` | 2,547 | `render/gpu/{callbacks,compose,damage,dumb,kms,mod,pinned,scene}`, `render/gpu/compose/{downscale,surface}`, `render/gpu/scene/{backdrop,draw,primitives}`, `render/gpu/scene/draw/overlays` |
| `wm-commit` | 2,363 | `commit`, `commit/{apply,color,cursor_surface,damage,hints,representation,subsurfaces,timing,viewport}`, `commit/apply/{attach,finish,steps}`, `commit/cursor_surface/pixels`, `commit/subsurfaces/{cache,layout}` |
| `wm-capture-ops` | 3,508 | `capture/{consent,cursor,flush,hdr,hdr_stream,indicator,jobs,lifecycle,pace,policy,share,underlay}`, `capture/handoff/idle_pages`, `capture/pace/copy`, `capture/share/{actions,picker,shortcuts}`, `capture/share/picker/output`, `capture/share/shortcuts/owner` |
| `wm-capture-window` | 1,800 | `capture/{exclude,source,window}`, `capture/window/{composite,direct,hidden,intake,tree}` |
| `wm-focus` | 1,757 | `input/{caps,ownership,pointer}`, `input/pointer/{coalesce,follow,frame_motion,grab,hit,recorder,space}` |
| `wm-window` | 3,278 | `drag`, `drag/{float,tile}`, `output/{hotplug,relayout,settings}`, `window_management/{arrange,layers,window}`, `handlers/pass`, `output/{output_scale,output_size}`, `session/autostart`, `session/spawn/screenshot` |
| `wm-seat` | 2,270 | `handlers/seat/{cursor_shape,input_lock,input_method,pointer_gestures,tablet}`, `handlers/seat/input_lock/relative`, `handlers/seat/input_method/{grab,method,popup,text_input}`, `handlers/seat/pointer_gestures/protocol` |
| `wm-selection` | 3,412 | `handlers/selection/{data_control,data_device,dnd,dnd_grab,dnd_offer,primary_selection,toplevel_drag}`, `handlers/selection/data_control/types`, `commit/drag_icon`, `xwayland/{buttons,host,interactive,keys,reconcile,visibility}` |
| `wm-surface-proto` | 1,953 | `handlers/shell/{decoration,positioner,toplevel_tag,xdg_shell}`, `handlers/surface/{alpha_modifier,background_effect,color_representation,commit_timing,content_type,single_pixel_buffer,subcompositor,tearing_control,viewporter}`, `handlers/surface/color_management/{creator,description,surface}`, `handlers/surface/shm/pool` |
| `wm-seat-proto` | 1,005 | `handlers/seat/{core,virtual_keyboard,virtual_pointer}`, `handlers/seat/input_lock/{constraints,inhibit}`, `handlers/seat/tablet/{pad,tool}`, `handlers/selection/{ext_data_control,wlr_data_control}`, `handlers/session/{idle_inhibit,idle_notify}` |
| `wm-shell-proto` | 4,109 | `handlers/{mod,pending}`, `handlers/shell/{activation,foreign_toplevel,foreign_toplevel_list,layer_shell,toplevel,toplevel_icon,xdg_dialog,xdg_foreign,xwayland_shell}`, `handlers/shell/foreign_toplevel/{events,requests}`, `handlers/shell/xdg_shell/popup`, `handlers/surface/{color_management,compositor,linux_dmabuf,linux_drm_syncobj,presentation,shm}`, `handlers/surface/linux_dmabuf/parameters`, `handlers/surface/linux_drm_syncobj/surface_requests`, `handlers/surface/subcompositor/place` |
| `wm-lifecycle` | 667 | `window_management/lifecycle`, `handlers/{cleanup,role}`, `handlers/cleanup/quiet` |
| `wm-input-route` | 1,458 | `input`, `input/{commands,key_delivery,key_event,keymap,layouts,pass,virtual_input}`, `input/input_devices/{apply,lifecycle,source,touch}` |
| `wm-desktop-proto` | 2,301 | `handlers/desktop/{panel,workspace}`, `handlers/desktop/panel/{capture,color,hold,icons,keyboard,launch,peek,primary,sketch}`, `handlers/output/{drm_lease,globals,output_power}` |
| `wm-lock` | 1,224 | `handlers/session/{security_context,session_lock,system_bell}`, `handlers/session/session_lock/{presented,recovery,surface}` |
| `wm-capture-proto` | 2,096 | `handlers/capture/{image_capture_source,image_copy_capture,share,share_launcher,wlr_screencopy}`, `handlers/capture/image_copy_capture/{cursor,frame_dispatch}`, `handlers/capture/share/{consent,pool,preview,session,sources}`, `handlers/capture/share/session/retarget` |
| `wm-backend-kms` | 3,427 | `backend/kms`, `backend/kms/{buffer,crtc_color,cursor,draw,flip,frame_trace,pacing,prepared,timing,vblank}`, `backend/kms/cursor/{color,plane}`, `backend/kms/draw/{cursor,dumb,steps}` |
| `wm-backend-display` | 3,311 | `backend/kms/{handoff,hdr_auto,hdr_switch,hotplug,monitors,pause,power,resume}`, `backend/kms/monitors/{find,light,link,look,settings}` |
| `wm-backend-loop` | 2,918 | `backend/{headless,mod}`, `backend/headless/{events,rotated,stress}`, `backend/kms/{devices,dispatch,fake_clock,routed,start}`, `backend/kms/dispatch/drm`, `backend/kms/seat/{read,release}`, `backend/kms/seat/read/vt`, `backend/kms/fake_clock/{compose,controls,pause,power,refresh,seat}` |
| `wm-profile-glue` | 2,117 | `profile`, `profile/{bisect,capture,dump,evidence,evidence_scored,issue,memory,session,timed}`, `profile/memory/{gauges,stats,surfaces}` |
| `stilra-wm` | 3,719 | `{args,config,ctl,dumps,lib,main,privilege,render,run}`, `bin/stilra/{main,report,shortcuts}`, `config/{notice,startup}`, `ctl/{live,live_facts,live_hdr,live_output}`, `handlers/test_control`, `handlers/test_control/windows`, `run/{boot,live,wake}`, `run/live/frame` |
| `wm-journey` | 2,268 | its `testing` module, the former `testing/` |

`wm-scanout-model` and `wm-dispatch-base` are not sized yet. The KMS types of the `State` closure leave the files of `wm-backend-core`, `wm-backend-kms` and `wm-scanout` for `wm-scanout-model`.

#### Upward calls to cut

Generated from MIR at `29efcf116` with the command under "Unsure": every call from a file of one crate in the table to a function defined in a file of a crate above it, 535 caller-crate, callee-crate and function triples. "Above" is the 6.4 order, with `wm-surface-proto` under `wm-selection`, `wm-seat-proto` under `wm-seat` and the model crates under `wm-state`. Not in it: calls through a trait (`<T as Trait>::f`), functions passed as values, and type or field references, which the compiler reports only when a crate is cut out. Cut each call before extracting the lower crate (rule 6), except those within O6, O8 and O12, which the order below satisfies by extracting the callee first.

##### Extraction order and parallel work

Each cluster converts its inherent impls (6.1c) and cuts its upward calls (6.1d) in the commit that extracts it, so the lines leave `wm/main` and the cap never rises.

1. **Model crates (6.2).** First the files without a `State` closure or upward calls: `wm-surface-model`, then the pure files of `wm-seat-model`, `wm-view-model` (`config/{overlay,style}` done; `Night`, its `Fade` and schedule from `render/night_light` done, the `State` methods stay for `wm-scene-color`; `render/hdr_white` done, and the `ColorControl`, `WhiteEase`, `SdrOutput`, `SdrHardware` and `OutputColor` types (`output_kernel` with them) and `login/report/note` whose `State` code stays for `wm-scene-color`) and `wm-capture-model`. These can run in parallel: no calls among them. `wm-commit-model` and `wm-gpu-model` come next and each cuts calls into `wm-commit-dmabuf` or `wm-scanout`.
2. **`wm-state`, then `wm-dispatch-base` (6.3).** Serial; everything below waits.
3. **Behaviour, O0 to O6 in order.** O0, O1, O2, O4 and O5 are one crate each. O3 calls both ways: cut `wm-scene-color` → `wm-scanout` (2 functions below; done), then extract `wm-scene-color` before `wm-scanout`. In O6 `wm-commit` leaves before `wm-gpu-effects`; `wm-profile-glue` is independent.
4. **O7:** `wm-gpu-imports` and `wm-capture-ops` in parallel. **O8:** `wm-capture-window` before `wm-gpu-frame`; `wm-focus` in parallel. **O9** calls both ways: cut `wm-window` → `wm-seat`, then extract `wm-window` before `wm-seat`.
5. **O10 to O14.** O10, O11 and O13 are one crate each. O12: `wm-input-route` before `wm-lifecycle`. O14: `wm-lock` before `wm-capture-proto`, which calls it.
6. Backend, harness and root as in 6.4 to 6.6.

The edits every extraction shares (root manifest, lockfile hash, crate tables, workflow lists, `crate-size-caps`) need one integrator when workers run in parallel.

##### Calls

- `wm-view-model` → wm-anim: `Peek::active`, `Peek::shown`, `Preview::active`, `Preview::shows`, `Overview::animating`, `Overview::visible`; wm-scene-color: `sdr_description`, `sdr_rows`, `OutputColor::frame_transform`, `OutputColor::options`, `OutputColor::surface_transform`; wm-gpu-effects: `shader_color`
- `wm-commit-model` → wm-commit-dmabuf: `Feedback::send`, `Feedback::with_formats`, `CopyState::ready`, `Watch::reset`
- `wm-gpu-model` → wm-scanout: `DirectPresent::buffer`, `DirectPresent::fault`, `DirectPresent::shm`
- `wm-capture-model` → wm-capture-ops: `release_idle_pages`; wm-capture-window: `ShareSource::window`, `Window::new`
- `wm-seat-model` → wm-ops-base: `disconnected`, `private_client`
- `wm-state` → wm-scene-color: none left (`Night` and its schedule moved to `wm-view-model`)
- `wm-ops-base` → wm-scene: `Views::color_of`, `Views::draws`, `Views::several`, `place_views`; wm-scene-color: `invalidate_shadows`, `update_outline_corners`, `OutputColor::resize_memory`, `start_sdr`, `start_with_target`, `stop`, `configure`; wm-commit-shm: `rescale_image`; wm-commit: `apply_client_cursor`; wm-capture-ops: `Consent::load`, `capture_canvas_changed`, `share_scope_request`, `stop_direct_captures`; wm-focus: `Coalesce::note_client_event`, `focusable_window`; wm-window: `take_output`, `keep_pointer`, `pointer_spot`, `MonitorSettings::of`, `MonitorSettings::rules`, `arrange`, `flush_client_events`; wm-selection: `launch`; wm-shell-proto: `Activation::set_time_scale`, `pass_activation_token`, `Lists::changed`, `OutputColor::surface_preferred`, `announce_output_color`, `set_output_color`; wm-lifecycle: `dispatch_clients`, `note_disconnect`; wm-input-route: `open_fake_input`; wm-desktop-proto: `announce_primary_output`, `announce_scale`, `output_by_id`; wm-lock: `SessionLock::locked`, `lock_outputs_changed`, `LockSurface::output`; wm-backend-loop: `Events::request_dump`, `Devices::release`; stilra-wm: `parse`, `companion_error`
- `wm-anim` → left after the 6.1d cuts: `input/pointer/button.rs` → `overview_button`; `Outline::{for_surface,damage_mark}`; `Picture::of`; `brightness_white` (now in `wm-scene-color`) → `ctl::persist`
- `wm-scene` → wm-scene-color: `Outline::animated`, `Outline::damage_mark`, `Outline::for_surface`, `Outline::shape`, `Outline::width`, `OutputColor::needs_icc_pass`; wm-scanout: `Composed::lose_targets`, `scan_out_fake`, `color_reaches_output`, `present_path`, `overlay_shows`; wm-commit-dmabuf: `Release::exchange`, `Release::merge`, `Release::pending`, `Release::submit`, `finish_dma_release`, `update_surface_feedback`, `current_key`; wm-commit-shm: `verify`; wm-gpu-effects: `gpu_capture_fresh`, `gpu_capture_ready`, `spread_damage`; wm-commit: `full_opacity`, `SurfaceTiming::slot`; wm-capture-window: `Exclusions::hides`; wm-window: `outline_color`; wm-shell-proto: `announce_output_color`, `set_output_color`; wm-lock: `lock_frame_shown`, `bell_flash_rect`; stilra-wm: `image_rect`, `uses_rounded_outline`
- `wm-scene-color` → wm-scanout: `hdr_output_copy`, `overlay_shows`; wm-commit-shm: `materialize_pixels`, `downscaled`, `materialize_scaled_pixels`, `native_scaled_image`, `drop_native_pixels`, `restore_pixels`; wm-gpu-effects: `supports_unified_hdr`; wm-commit: `current_color`, `surface_color`, `full_opacity`; wm-gpu-imports: `restore_color_pixels`, `converts`, `pixels_color`, `reread_half_float_on`, `samples_current`, `read_pixels`; wm-capture-ops: `refresh_indicator_colors`; wm-gpu-frame: `clear_blur_caches`, `damage_full`; wm-window: `MonitorSettings::primary`; wm-shell-proto: `position_popups`, `set_output_color`; wm-desktop-proto: `send_color_state`; wm-lock: `SessionLock::locked`, `bell_flash_rect`; stilra-wm: `image_rect`
- `wm-scanout` → wm-commit-dmabuf: `import_lease`, `shown_acquire`; wm-commit: `surface_color`, `Tearing::requested`, `full_opacity`; wm-gpu-imports: `adopt`, `show_renderer_notice`; wm-gpu-frame: `kms_compose`; wm-lock: `lock_composing`, `bell_flash_rect`; wm-backend-core: `Clips::commit_scratch`, `Clips::scratch`, `acquire`, `grow`, `scanout_format`, `GpuStreak::landed`, `Imports::fb`, `Imports::flip`, `Imports::into_framebuffers`, `Imports::queue`, `acquire_fence`, `fb_source`, `note_cursor_request`, `profile_refusal`, `repair_scanout_leases`; wm-backend-kms: `Buffer::release`, `CursorImages::fb`, `CursorImages::size`, `direct`, `test_planes`; stilra-wm: `image_rect`
- `wm-commit-dmabuf` → wm-commit-shm: `finish_scaled_import`, `import_size`, `kept_size`, `start_shm_copy`, `trace_shm_copies`; wm-commit: `apply_commit`, `current_color`, `next_color`, `inherit_roleless_pixels`, `Tearing::commit_slot`, `RepresentationState::current`, `RepresentationState::next`, `Tree::members`, `Tree::retire`, `apply_tree_layout`, `Constraint::deadline`, `SurfaceTiming::constraint`, `SurfaceTiming::slot`; wm-gpu-imports: `adopt`, `needs_copy`, `read_half_float`, `relative_half_float`, `reread_half_float`, `sampled`, `samples_current`, `stop_sampling`; wm-gpu-frame: `damage`; wm-capture-window: `capture_commit`; wm-focus: `Coalesce::note_client_event`; wm-window: `has_role`; wm-shell-proto: `position_children`
- `wm-commit-shm` → wm-commit: `current_color`, `subsurfaces_settled`, `SurfaceTiming::idle`, `SurfaceScale::commit`; wm-gpu-imports: `keeps_sampling`, `samples_current`, `commit_extent`, `commit_prepared`, `commit_return`, `commit_rows`, `discard_commits`, `release_commits`, `take_pixels`, `takes_commits`, `copies_shm`, `flush_shm_hold`, `hold_shm`, `holds_shm`, `imports_shm`, `shm_cause`, `shm_miss`; wm-capture-ops: `capture_idle_pages_ready`; wm-gpu-frame: `damage`; wm-capture-window: `preview_reader`; wm-window: `flush_configures`, `request_repaint`, `is_wallpaper`, `has_role`, `tile`; wm-lifecycle: `note_callback_request`; wm-lock: `SessionLock::locked`
- `wm-gpu-effects` → wm-commit: `full_opacity`; wm-gpu-imports: `Texture::shown`, `hdr_cube`, `sdr_sprites`, `shown`, `sdr_shade`, `veil_after_capture`, `converted_area`, `shadowless`, `without_texture`, `gpu_lost`; wm-capture-ops: `has_pq_pixels`, `reads_pq_stream`, `Strip::pixel`; wm-gpu-frame: `opaque_wallpaper`, `paint_below`, `background`, `draw`, `indicator`, `paint`, `paint_whole`, `paint_whole_excluding`, `blit`, `border`, `solid`; wm-capture-window: `Exclusions::hides`, `Exclusions::overview_redacted`; wm-lock: `SessionLock::locked`
- `wm-commit` → wm-gpu-imports: `refresh_color`; wm-gpu-frame: `damage`; wm-capture-window: `Exclusions::hidden`, `capture_commit`; wm-focus: `Coalesce::invalidate_hit_cache`; wm-window: `arrange_after_commit`, `arrange_after_hint`, `LayerLayout::rect`, `LayerLayout::to_physical`, `layer_exclusive`, `float_from_hint`, `has_role`, `map_window`, `set_outline`, `starts_floating`, `window`; wm-seat: `pointer_focused`, `position_input_popups`; wm-selection: `commit_drag_icon`; wm-shell-proto: `queue_initial_toplevel_configure`, `popup_rect`, `position_children`; wm-lifecycle: `unmap_surface`; wm-desktop-proto: `launch_surface_mapped`
- `wm-profile-glue` → wm-shell-proto: `ToplevelIcons::retained_bytes`; stilra-wm: `reload`
- `wm-gpu-imports` → wm-gpu-frame: `Renderer::forget`, `Renderer::new`, `retire`, `gpu_complete`, `headless_compose_inner`; wm-window: `flush_configures`; wm-lock: `SessionLock::locked`
- `wm-capture-ops` → wm-capture-window: `Exclusions::clear`, `Exclusions::has_overlay`, `Exclusions::is_empty`, `Exclusions::mode`, `Exclusions::update`, `ShareSource::content`, `ShareSource::resolve`, `ShareSource::window`, `Tree::readback_pending`, `Window::bounds`, `Window::key`, `Window::members`, `Window::prepare`, `Window::resize`, `Window::staging`, `Window::take_staging`, `buffer_bounds`, `Image::pixels`, `flush_window_capture`, `find`, `present_hidden`, `mark_captured`; wm-seat: `shortcuts_inhibited`; wm-shell-proto: `Lists::changed`; wm-desktop-proto: `notification_hold`, `panel_capture_changed`, `panel_capture_ended`; wm-lock: `SessionLock::locked`; wm-capture-proto: `pool_allocated`, `stop_client_streams`, `stop_stream`
- `wm-gpu-frame` → wm-capture-window: `Exclusions::hides`, `Exclusions::mode`; wm-window: `is_panel`, `outline_color`; wm-lock: `lock_frame_shown`, `bell_flash_rect`; wm-backend-core: `repair_scanout_leases`, `scanout_cursor_refused`
- `wm-capture-window` → wm-lock: `SessionLock::locked`
- `wm-focus` → wm-window: `cancel_window_drag`, `drag_button`, `drag_motion`, `arrange`, `arrange_focus_only`, `focus_clicked_layer`, `window`; wm-seat: `set_cursor_shape`, `constrain_motion`, `input_lock_pointer_left`, `has_relative`, `shortcuts_inhibited`, `ime_forwarding`; wm-selection: `dnd_button`, `record_grab`, `update_pointer_dnd`, `pass_xbutton`, `release_xbutton`, `check_clicked_xfocus`; wm-shell-proto: `ModalBlocks::blocks`, `modal_blocks`, `dismiss_popup`, `inside_popup_grab`; wm-input-route: `dispatch_key`, `commit_modifiers`, `finish_key_modifiers`, `modifiers`, `update_modifiers`; wm-lock: `SessionLock::locked`
- `wm-window` → wm-seat: `set_cursor_shape`, `input_lock_geometry`, `position_input_popups`, `cancel_workspace_swipe`; wm-selection: `FixedAxis::point`; wm-shell-proto: `Lists::changed`, `flush_foreign`, `apply_initial_fullscreen`, `take_toplevel_configure`, `is_dialog`, `position_popups`, `release_popup_grabs`, `position_children`; wm-lifecycle: `unmap_surface`; wm-input-route: `change_focus`; wm-desktop-proto: `notification_hold`, `flush_panel`, `announce_focused_output`, `focused_output_unannounced`, `sync_workspace_groups`, `announce_scale`, `output_by_id`, `register`, `register_output`, `forget_output_power`; wm-lock: `SessionLock::locked`, `SessionLock::watcher_managed`, `lock_outputs_changed`, `lock_presented`, `recover_lock`, `LockSurface::arrange`, `LockSurface::is_alive`, `lock_surface_id`; stilra-wm: `flush_test_control`, `has_test_control_pending`
- `wm-seat-proto` → wm-seat: `input_lock_focus`, `input_lock_geometry`, `ime_keyboard_source`, `ime_keyboard_source_done`; wm-input-route: `init_keyboard`, `refresh_virtual_input`, `virtual_button`, `virtual_key`, `virtual_keymap`, `virtual_modifiers`
- `wm-seat` → wm-lifecycle: `reset_for_role`, `role_taken`; wm-input-route: `execute`, `active_keymap`; wm-lock: `SessionLock::locked`
- `wm-surface-proto` → wm-selection: `popup_grab_allowed`; wm-shell-proto: `mark`, `Toplevel::new`, `check_popup_parent`, `hidden_popup_rect`, `popup_rect`, `position_popups`, `OutputColor::next_id`, `stage_place`; wm-lifecycle: `destroy_subsurface`, `reset_for_role`, `role_taken`
- `wm-selection` → wm-shell-proto: `Activation::set_urgent`, `Lists::changed`, `activate_toplevel`, `position_children`; wm-input-route: `change_focus`, `cancel_touches`, `change_xfocus`, `release_delivered_keys`, `replay_xkey`; wm-desktop-proto: `launch_token_used`; wm-lock: `SessionLock::locked`
- `wm-shell-proto` → wm-lifecycle: `note_callback_request`, `note_resource_loss`, `new_surface`, `prepare`; wm-input-route: `change_focus`; wm-desktop-proto: `flush_panel_icons`, `is_trusted_panel`, `launch_started`, `launch_token_used`, `register`, `output_by_id`; wm-lock: `register`, `unrestricted`, `SessionLock::locked`; wm-capture-proto: `register`; stilra-wm: `register`
- `wm-lifecycle` → wm-input-route: `cleanup_touch`, `refresh_virtual_input`
- `wm-input-route` → wm-desktop-proto: `broadcast_keyboard_layout`, `show_panel`; wm-lock: `SessionLock::locked`; stilra-wm: `launch_program`, `spawn_command`
- `wm-desktop-proto` → wm-lock: `unrestricted`, `SessionLock::locked`; wm-capture-proto: `preview_window`, `stop_stream`
- `wm-backend-core` → wm-backend-kms: `Buffer::new`, `CrtcColor::new`, `Pointer::new`, `atomic`, `Pace::new`, `Prepared::new`; wm-backend-display: `watch`; wm-backend-loop: `Devices::discover`, `Devices::input`, `Devices::new`, `arm_flip`
- `wm-backend-kms` → wm-backend-display: `Monitors::new`, `Power::hopeless`, `retrain`, `wake_refused`; wm-backend-loop: `Devices::numbers`
- `wm-backend-display` → wm-backend-loop: `Devices::find`, `Devices::input`, `Devices::numbers`, `Devices::resume`, `Routed::classify`, `Routed::pointer`, `Routed::register`, `Routed::touch`, `PreparedPlanes::beside`, `PreparedPlanes::install`, `PreparedPlanes::new`
- `wm-backend-loop` → stilra-wm: `after_draw`, `first_frame`

#### State fields per behaviour crate

Fields reached as `state.x` / `self.x`, most used first. Where one function needs only a few of them, pass those as a narrow `&mut` context instead of `&mut State`.

- `wm-ops-base` (28): session, outputs, surfaces, model, dirty, trace, pointer, displays …
- `wm-anim` (20): render, surfaces, dirty, session, model, trace, seat, outputs …
- `wm-scene` (19): surfaces, views, callbacks, dirty, render, direct, model, pointer …
- `wm-scene-color` (18): render, surfaces, dirty, hdr, trace, capture, views, outputs …
- `wm-scanout` (13): direct, surfaces, trace, dirty, pointer, render, model, capture …
- `wm-commit-dmabuf` (14): sync, surfaces, render, trace, dirty, shm, views, direct …
- `wm-commit-shm` (16): surfaces, shm, render, dirty, sync, model, session, trace …
- `wm-gpu-effects` (16): render, surfaces, capture, dirty, views, scratch, pointer, model …
- `wm-gpu-imports` (12): render, surfaces, dirty, pointer, clock, trace, w, h …
- `wm-gpu-frame` (17): render, clock, dirty, sync, surfaces, trace, capture, direct …
- `wm-commit` (20): surfaces, model, sync, trace, dirty, pointer, style, serial …
- `wm-capture-ops` (25): capture, consent, surfaces, session, trace, outputs, sync, pointer …
- `wm-capture-window` (9): surfaces, capture, trace, pointer, clock, displays, session, shm …
- `wm-focus` (16): pointer, seat, surfaces, model, serial, outputs, drag, session …
- `wm-window` (25): model, outputs, pointer, surfaces, session, displays, drag, dirty …
- `wm-seat` (11): seat, ime, serial, pointer, session, focused, surfaces, dirty …
- `wm-selection` (19): selection, surfaces, session, x, seat, focused, model, serial …
- `wm-shell-proto` (21): surfaces, shell, model, displays, session, outputs, dirty, focused …
- `wm-lifecycle` (22): surfaces, seat, cleanup, trace, session, displays, shell, shm …
- `wm-input-route` (16): seat, serial, model, x, session, focused, pointer, trace …
- `wm-desktop-proto` (15): panel, displays, session, outputs, model, surfaces, shell, capture …
- `wm-lock` (17): session, overlays, outputs, trace, sync, shell, focused, clock …
- `wm-capture-proto` (11): capture, consent, sync, dirty, session, outputs, trace, w …
- `wm-backend-kms` (16): pointer, render, clock, direct, dirty, trace, capture, diagnostics …
- `wm-backend-display` (12): hdr, outputs, seat, render, trace, direct, dirty, clock …
- `wm-backend-loop` (18): clock, seat, render, trace, direct, dirty, pointer, sync …
- `wm-profile-glue` (13): diagnostics, surfaces, render, dirty, session, w, h, sync …
- `stilra-wm` (27): overlays, render, style, session, dirty, seat, outputs, w …

---

### Final Merge & CI Promotion (`[ ]` PENDING)

- `[ ]` Verify empty `crate-size-caps` / `error-result-baseline` / `quality-baseline`, `.target/debug/stilra-dev health`, `.target/debug/stilra-dev check-docs-sync --base origin/main`, and `.target/debug/stilra-dev opt lint`.
- `[ ]` Fast-forward `dev` to the verified refactor branch and push `dev` to `origin`.
- `[ ]` Merge `dev` → `staging` and push `staging` to `origin`.
- `[ ]` Watch GitHub Actions via `gh run list` / `gh run view --log-failed` and fix any CI/Nix/nightly/journey failures until `staging` is green.
- `[ ]` Open PR `staging` → `main` (`promote-staging`) and verify `main` CI is green.
