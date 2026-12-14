# Verification

## Isolation
Private `scripts/dev/sandbox`: no real display/input, network, builds or Nix in tests. Render nodes/read-only DRM/PCI sysfs allowed. Wait until ready; unexpected warnings/errors fail.

## Interactions and regressions
- Check affected real, visible interactions, renderers, scales and journeys; inspect native shots. Synthetic clients only for otherwise unreachable paths; no synthetic layout assertions ([test policy](../testing/policy.md#shape)).
- Observable change: freeze a test-only checkpoint on the original revision before edits. Prove intended red on the original defect (plant a targeted product fault only if needed), then green with identical tests. Setup failure/panic is not red. [Journey commands](../testing/journey.md#commands).

## Test policy
- [Test policy](../testing/policy.md): named risks, no stored evidence, zero known-red, no retry-to-pass (diagnostic reruns only), one pass by default.
- `just lint`: `check-guards`, `check-quality`, `check-test-switches`, `check-crates`, `check-deps`. [Conventions](../architecture/architecture.md#conventions): rule, reason, check. Named exceptions in `scripts/checks/`; enforced caps/baselines only shrink, crate size advisory.
- `check-packages`: builds `wm` without `testing` to catch gated-module build errors.
- Run `scripts/dev/dev just tool check-advisories` outside the sandbox to refresh RustSec and audit `Cargo.lock`. Use `--no-fetch` with a local database. The [VM verification workflow](../../.github/workflows/agent-vm.yml) runs the online check in its packages suite on manual dispatch and selected branches. Main has no continuous advisory gate. Local tests use an isolated offline fixture.

## Checks
- `just verdict`: changes since green (`.target/verdict-green`). Manifest/lockfile/build script/Nix/tooling/unknown changes run all.
- `just gate --changed`: lint, affected tests incl. Rust journeys, tier-2 `journey-boot gate` for session changes (omit `--changed` for all). Docs-only changes use `just check-docs`; `just check` also builds release artifacts.
- `just full`: normal gate, full-only journeys (`journey-boot gate --full-only`), then `vm-test`, sequentially. Guest/session changes need `just vm-test` before push. Without `/dev/kvm`, only boot proof; exit 0 with `REDUCED ... not a full pass` (read summary).
- Evidence applies only to the same revision and conditions. Record commands, results, SHA, evidence, missing checks and blockers.

## Build profile
- Iteration (`just session`, `bench*`, `dmabuf-gpu-profile`, `share-real`, their `WM_BENCH_EXE` helpers): `bench-fast` inherits release, no LTO, 16 codegen units, incremental, line-table debug. `STILRA_BENCH_PROFILE` defaults bench-fast; `.justfile` exports, `stilra-bench`/`scripts/dev/session` read, sandbox passes through. Artifacts `.target/<profile>/`.
- Iterate/A-B within one profile. `STILRA_BENCH_PROFILE=release` for reported numbers, gates (`bench-gate`, `bench-round`), gains below ~5%, LTO-sensitive/non-CPU-frame measurements (startup/RAM). `just build`, Nix, shipping always release. Journeys use `flow`; lint, `cargo flow-test`, flow builds share artifacts per feature set (workspace vs `-p` distinct; clippy check metadata separate).
- For before/after numbers, build the release baseline before edits into `.target/base` (`STILRA_BENCH_PROFILE=release just bench-ram-snapshot .target/base`). `just bench-ram` = `journey-boot ram` (`libs/support/journey-boot/src/ram*.rs`); cannot boot = NOT MEASURED.
