# Build and check reference

Commands run in the [development environment](dev-shell.md); definitions live in the [Justfile](../../.justfile) and [dev tool](../../tools/dev/src/ops/).

## Checks

| Command | Scope |
| --- | --- |
| `just verdict` | Affected build/tests since `.target/verdict-green`, else branch versus main; no doctests. |
| `just check-docs` | Markdown-only: documentation and repository checks; no product tests/builds. |
| `just tool check-agent-context` | Required role/design/style routes and native instruction entrypoints; fails on missing guidance. |
| `just tool check-docs-sync [--base REF]` | Changed code/build/config/tests require a nonempty changed project document; relevance still needs review. |
| `just lint` | Format changed Rust; source rules, shaders and scoped Clippy. |
| `just check-packages` | Affected binary/library default features, including WM without `testing`. |
| `just gate --changed` | Lint, affected tests/doctests; tier 2 when [session paths](../../tools/dev/src/ops/gate.rs) change. |
| `just gate` | All test crates and normal tier-2 cases. `--no-cache` reruns stages already passed on identical clean inputs. |
| `just check` | Formatting/source rules/Clippy, package checks, workspace tests, normal journeys, release builds. |
| `just full` | Uncached normal gate → full-only journeys → VM, sequentially. |
| `just vm-test` | [Guest/PAM/session integration](../testing/journey-nixos-vm.md); without usable KVM, exit 0/`vm-test REDUCED` means boot proof only. |

Manifest/lockfile/build-script/Nix/tooling/unknown changes select all test crates. Logs: `.target/logs/gate-*.log`, `.target/logs/verdict.log`. [Harness isolation](../testing/journey.md#harness) and [hardware coverage](../testing/hardware-test.md) describe execution limits.

## Source checks

Lint covers crate/dependency boundaries, UI ownership, clocks/test switches and [coding checks](../architecture/component-boundaries.md#source-checks), including stored-artifact guards. Baselines/allowlists: `scripts/checks/`; crate size is advisory. `just tool` lists individual commands.

Agent context validation is also part of `check-docs` when agent policies are present. Lint runs documentation synchronization against the branch base, including uncommitted changes. The [agent-policy workflow](../../.github/workflows/agent-policy.yml) checks tooling and documentation on pull requests with an explicit base commit. [Context loading and review](agent-workflow.md) explain the manual relevance and visual-quality gates.

`just tool check-advisories` runs outside the sandbox, refreshing RustSec and auditing `Cargo.lock`; `--no-fetch` uses a local database. [CI packages](dev-shell.md#ci-verification) runs it online; main has no continuous advisory gate. Audit tests use an isolated offline fixture.

## Build profile

| Profile | Purpose/settings |
| --- | --- |
| `flow` | Journeys/tests: dev assertions, optimization 1, incremental; build/test/Clippy share compatible artifacts. |
| `bench-fast` | Session/bench iteration, `dmabuf-gpu-profile`, `share-real`, `WM_BENCH_EXE`: release-derived, no LTO, 16 codegen units, incremental, line-table debug. |
| `release` | Shipping, Nix, `just build`: fat LTO, one codegen unit. |
| `vmtest` | NixOS tests: release-derived without LTO; excludes shipped-release validation. |

`STILRA_BENCH_PROFILE` defaults to `bench-fast`; Just exports it, tools/session read it, sandbox forwards it. `bench-gate`/`bench-round` force `release`. Artifacts: `.target/<profile>/`; workspace/package feature sets and Clippy metadata have separate fingerprints.

[Cargo.toml](../../Cargo.toml) records ~6 s incremental WM builds versus 152 s release, WM CPU within ~5% on that workload/host.

## Benchmarks

| Command | Interface/output |
| --- | --- |
| `just bench [quick] [--area AREA]` | Compositor latency/resource JSON; `--full` expands coverage. Minimal/area reports accept `--output FILE`; standalone modes: `output-color`, `effects`, `capture`. [Options](../../tools/bench/src/stage/args.rs). |
| `just bench-stage2` | Repeated headless JSON; `--area AREA`, `--only SCENARIO --output FILE`, `--smoke`, `--gpu-dmabuf`. [Selection constraints](../../tools/bench/src/stage/stage2.rs). |
| `just bench-idle` | RSS/PSS, CPU and wakes; `--only cases\|desktop`, `--cases LIST`, `--scenarios LIST`, `--seconds N`, `--runs N`, `--window SECONDS`, `--modes sdr,hdr`. Desktop results: `.target/bench-idle/runs.json`. [Cases/options](../../tools/bench/src/idle.rs). |
| `just bench-ram [BASE [CANDIDATE]]` | Per-process desktop-state memory via `journey-boot ram`; alternating `--pairs N`, `--output FILE` JSON lines, `--greeter-only`. `just bench-ram-snapshot DIR` copies executables. **NOT MEASURED** lists unsupported states; execution failures fail the run. |
| `just bench-gate BEFORE AFTER`, `just bench-round BEFORE AFTER` | Compare saved Stage-2 JSON; `--release-dirs` measures binary directories. [Comparison options](../../tools/bench/src/compare/mod.rs). |

`just bench-idle --only desktop --scenarios callback-loop` measures syscalls/cycle and /turn in a separate `strace` pass, excluding tracing cost from CPU/wakes. Other scenarios include `scale2-shm-30hz` and `desktop`; cases cover empty/loaded SDR/HDR, profiling and pointer motion.

Low-level [`wm-bench surface burst`](../../packages/wm/wm-bench/src/surface/burst.rs) sends `WM_BENCH_BURST` commits/callback (default 8), limited by buffer release. `WM_BENCH_BUFFER=udmabuf WM_BENCH_SYNCOBJ=1` exercises DMA-BUF/explicit sync. [Profiler fields](../architecture/profiler.md#report-fields).

### Interactive stress

[`just bench-stress`](../../tools/bench/src/stress/options.rs) defaults to 100 windows at 5120×1440, scale 1.15: Firefox, Files, foot and scale-2 fillers. Parameters: `--windows`, `--firefox`, `--files`, `--terminals`, `--workspaces`, `--rounds`, `--size`, `--scale`, `--no-perf`, `--out DIR` (default `.target/stress`). Interactive rounds enable Panel/animations and cover cursor bursts, Dashboard/previews, Super+W, retiles, order reversals and mixed actions.

Launches allow 400 ms each for Firefox/Files/foot. Only matching child PID, executable, Wayland client and mapped app ID end the grace early; final window-count validation is separate. Spawn-only `--rounds 0` retains the full grace and skips both subsequent probes:

| Mode | Separate private session and output |
| --- | --- |
| `--desktop-only` | 1280×800 shipped-shortcut/app probe with fixture devices/private services. Dialogs are cancelled; lock/greeter/power stop at UI. No authentication, hardware changes or power requests. `--terminals 0` substitutes a fixture window. `desktop.md`: mapped surfaces, confirmed actions, missing cases, durations. |
| `--focus-only` | Firefox/Task Manager stationary, within-window, crossing and recovery intervals; identities/exact focus transitions validated. `firefox-focus.md`: WM CPU and interval results. Mixed runs omit this probe with `--firefox 0`. |

`--desktop-only` and `--focus-only` are mutually exclusive. Normal interactive runs execute both probes after the mixed workload/idle interval. Incomplete probes fail. `<out>/<capture>/stress.md` and `report.md` contain phase CPU/PSS, pointer-roundtrip lag, frame misses and no-input recovery; CPU/PSS includes profiling. Headless output has no input-to-present timing. Workload duration is separate from total elapsed, which includes setup/probes/profile/teardown; wrapper builds precede both. [Runner/report implementation](../../tools/bench/src/stress.rs).
