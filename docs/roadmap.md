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

> **Harness & Remaining Queue Note:** This branch uses `agent task` (`.agent.toml`) with `export PATH="$HOME/.local/bin:$PATH"`. If resuming in the existing VM, run `agent task` directly; if resuming on a fresh clone/VM without local harness task state, run `agent task` to initialize and add the remaining Wave 4–6 and Merge & CI tasks from this roadmap. The 6 active remaining oversized runtime crates are tracked in `tools/scripts/checks/baselines/crate-size-caps`.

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

**Progress:** **14 of 15 oversized runtime crates DONE** (`sys-vulkan`, `wm-session`, `share-guard`, `files-ops`, `files/main`, `screenshot/editor`, `panel/system`, `task-manager/main`, `panel/main`, `wm-portal`, `wm-portal-picker`, `wm-kms`, `wm-profile-report`, `stilra-wm/profile`); **1 remaining** in `tools/scripts/checks/baselines/crate-size-caps` (`stilra-wm/main`).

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
| Wave 6+ | `stilra-wm/main` (`131.4k -> <= 5k` in slices 6A–6F) | `[ ]` PENDING | Cloud VM + HW `tty-check` | — |
| Merge & CI | Fast-forward `dev`, merge `dev` → `staging`, fix all CI failures, PR `staging` → `main` (`promote-staging`) | `[ ]` PENDING | GitHub Actions CI | — |

---

### Wave 1 — Foundation (`[x]` DONE)

- `[x]` **1A: Logging, Flight Recorder, Stall Warnings & Diagnostic Bundle** (`libs/support/log` + `packages/stilra-wm/session/src/report/`)
  - Lock-free fixed-size flight-recorder ring in `stilra-log` (**0 heap allocs** in steady state, proved by `CountingAlloc`).
  - Structured error-chain logging + rate-limited repeat suppression.
  - Zero-alloc `StallGuard` slow-op warnings (e.g., main-loop block >16 ms, slow KMS/D-Bus/disk ops).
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
  - **Needs the owner (`.github/`):** `ci.yml:590-594` and `:674` no longer select the tests that moved into the new crates, and the compositor clippy lists at `ci.yml:270-274` and `fast.yml:111-115` omit the five new crates.
- `[x]` **4B (2 Upper Crates + Facade `<= 5,000` + Wave 4 Checkpoint):** Extract `stilra-sys-vulkan-effects`, `stilra-sys-vulkan-hdr` and the further splits needed for a `<= 5,000`-line facade with an unchanged public API, remove the `crate-size-caps` row, re-pin `nix/lib/audited-hashes.nix`. *(Requires owner `tty-check` + staging CI GPU/VRAM hardware confirmation.)*
  - **4B result (dev-profile quick builds, not release):** five crates extracted (`resources` < `frame` < `commit`, `effects` < `hdr` < facade). `stilra-dev crate-sizes` after merging the 4A review fixes: facade `2,145` (from `13,030`), resources `1,784`, frame `3,490`, commit `1,423`, effects `2,608`, hdr `4,682`. The facade keeps the public wrapper types; upper crates add methods through extension traits (static dispatch).
  - **Measured, median ns, before → after the optimization → after extraction (0 allocs after):** superseded commit drop `344.7 -> 127.6 -> 127.4`, downscale scissors `831.9 -> 455.9 -> 462.7`, HDR post-capture clips `228.0 -> 19.2 -> 18.1`.
  - **Not verified:** the `sys-vulkan*` tests pass on the VM's Lavapipe (cases needing `/dev/udmabuf`, external copy or DRM modifiers print `skipped`); no GPU hardware, `check-shaders` (no `glslangValidator`) or Nix run. The owner `tty-check` and staging CI are still pending.
  - **Needs the owner (`.github/`):** `ci.yml:611-612` and `:643-650` still filter `stilra-sys-vulkan` for `effect_pool` tests, now in `stilra-sys-vulkan-resources`; `:727` selects only the facade's unit tests; the clippy lists at `ci.yml:297-298` and `fast.yml:121-122` omit the new crates.
  - **Open, pre-existing (not fixed):** safe code can still reach invalid Vulkan use two ways: swapping the `Layer`s of two canvases through their `DerefMut` to `Paint`, and dropping a `Layer` without `finish()` and then calling `uploads.paint()`.

---

### Wave 5 — `stilra-wm` Peripheral Crates (`[ ]` PENDING)

- `[ ]` Two-step audit/optimize -> extract splits (`<= 5,000` lines each) + `#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]`:
  - `packages/stilra-wm/session` (`5,024 -> 5,000` — `[x]` `<= 5,000`, audited and hardened in Wave 5; no line headroom left)
  - `packages/stilra-wm/profile-report` (`5,205 -> 4,036` + `wm-profile-memory` `1,213` — `[x]`; `kernel_json` allocations `6,226 -> 128` (dev-profile bench). Release figures from independent review vs `23f3176`: before the `smaps` header-test fix `kernel_json` +10%, `snapshot_json` +9.5%; after it `kernel_json` -3%, `snapshot_json` `8.85 -> 8.60 ms`, `observe` `15.82 -> 12.81 ms`)
  - `packages/stilra-wm/portal-picker` (`8,675 -> 4,346` + `wm-portal-picker-ui` `4,565` — `[x]` split, audited, `CountingAlloc`; `tty-check` pending)
  - `packages/stilra-wm/kms` (`10,707 -> 1,304`; `kms-plan` 4,662, `kms-scanout` 1,911, `kms-heads` 1,599, `kms-timing` 1,496 — `[x]` audited and split. **KMS and pacing behaviour not verified on real hardware:** no `tty-check`, journeys or VM tests ran; owner `tty-check` + staging CI required. Benches: independent review measured `planes/frame_12` in release at ~155 ns before the last split commit and ~176 ns after it; the two `#[inline]` hints that commit added on this path are removed, **not re-measured** (optimized builds were refused in the worker harness).)
  - `packages/stilra-wm/portal` (`11,826 -> 4,623` — `[x]` split into `wm-portal-core`, `wm-portal-capture`, `wm-portal-shortcuts`; *(staging CI journeys and owner `tty-check` pending)*)
  - `packages/stilra-wm/profile` (`32,648 -> 3,550` — `[x]` split into `profile-base` **1,970**, `profile-symbols` **2,502**, `profile-proc` **3,698**, `profile-memory` **4,709**, `profile-frames` **4,298**, `profile-gpu` **2,477**, `profile-stacks` **4,637**, `profile-trace` **3,892**, `profile-report-cli` **1,230**; hot paths audited in `base`, `trace`, `proc` and `memory`. Release medians, measured by the independent reviewer: `proc` details for 16 threads `346/340 µs -> 160/152 µs`, event push `48 -> 21–22 ns`, memory summary `9.3/9.7 ms -> 6.9/7.0 ms`; trace merge and full report show no clear gain. Dev-profile (unoptimized) median/p95/worst, measured by the worker: `proc` details `1.36/1.56/1.63 ms -> 457/494/895 µs` (`2,866 -> 722` allocs), event push `364/391/411 -> 225/232/233 ns` (`1 -> 0` allocs), memory summary `75.5/82.1/110.7 -> 50.2/53.8/54.4 ms` (`253,778 -> 167,742` allocs).)
- `[ ]` Re-pin `nix/lib/audited-hashes.nix` for new workspace crates.
- `[ ]` **Wave 5 Checkpoint:** Before/after benches + `CountingAlloc` + full tests + `stilra-dev health` + independent review + update `docs/roadmap.md` + push. *(KMS/pacing changes require owner `tty-check` + staging CI hardware confirmation.)*

---

### Wave 6+ — `stilra-wm/main` (`131,437 -> <= 5,000` in Ordered Slices, `[ ]` PENDING)

Each slice follows the two-step audit/optimize -> extract rule with zero `dyn` on hot paths, narrow `&mut` sub-contexts, before/after benches + `CountingAlloc`, `nix/lib/audited-hashes.nix` re-pin, independent review, and checkpoint push:

- `[~]` **Slice 6A:** `testing/` (6.2k) & `capture/` (9.7k). Done: state-free test client and clock → `wm-testkit` (`wm/main` `131,469 -> 130,814`). Remaining: mostly `impl State` over types of 6B–6F, so take it after `state/` types move to lower crates; a few small state-free files (e.g. `capture/share/shortcuts/policy.rs`) could move now.
- `[ ]` **Slice 6B:** `commit/` (14.3k) — SHM, DMA-BUF, syncobj, scaled
- `[ ]` **Slice 6C:** `backend/` (18.7k) — KMS, headless, scanout, flip timing *(hardware `tty-check` confirmation)*
- `[ ]` **Slice 6D:** `handlers/` (24.7k) — shell, surface, seat, selection, output, panel, IME
- `[ ]` **Slice 6E:** `render/` (36.6k) — GPU scene, HDR/PQ, effects/blur, `shm_holds`, views, animations *(hardware `tty-check` confirmation)*
- `[ ]` **Slice 6F:** `state/` (4.2k), `input/` (3.4k), `session/` (2.5k), `profile/` (2.6k), thin wiring root (`<= 5,000` lines) + **empty `tools/scripts/checks/baselines/crate-size-caps` ledger!**

---

### Final Merge & CI Promotion (`[ ]` PENDING)

- `[ ]` Verify empty `crate-size-caps` / `error-result-baseline` / `quality-baseline`, `.target/debug/stilra-dev health`, `.target/debug/stilra-dev check-docs-sync --base origin/main`, and `.target/debug/stilra-dev opt lint`.
- `[ ]` Fast-forward `dev` to the verified refactor branch and push `dev` to `origin`.
- `[ ]` Merge `dev` → `staging` and push `staging` to `origin`.
- `[ ]` Watch GitHub Actions via `gh run list` / `gh run view --log-failed` and fix any CI/Nix/nightly/journey failures until `staging` is green.
- `[ ]` Open PR `staging` → `main` (`promote-staging`) and verify `main` CI is green.
