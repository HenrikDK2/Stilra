# Shared verification

## Isolation
Private `scripts/dev/sandbox`: no real display/input, network, builds or Nix inside tests; render nodes and read-only DRM/PCI sysfs allowed. Wait for readiness; unexpected warnings/errors fail.

## Interactions and regressions
- Verify affected real interactions, renderers, scales and journeys; synthetic clients only for inaccessible paths.
- [Test policy](../testing/policy.md#shape): real visible interactions, no synthetic layout assertions; inspect native shots.
- Observable change: freeze test-only checkpoint against assigned base before product edits. Prove red by planting product fault, then green with identical approved tests. Only intended assertion failure counts, not setup failure/panic. [Journey commands](../testing/journey.md#agent-quick-reference).

## Test policy
- [Test policy](../testing/policy.md): named risks, no stored evidence, zero known-red, no retries, 20/20 per case.
- `just lint` runs `check-guards`, `check-quality`, `check-test-switches`, `check-crates`, `check-deps`. [Conventions](../architecture/architecture.md#conventions): rule, reason, check. Named exceptions in `scripts/checks/`; caps/baselines only shrink.
- `check-packages` builds `wm` without `testing` to catch gated-module errors in product builds.

## Assigned gates
- `just verdict`: changes since last green (`.target/verdict-green`); manifest/lockfile/build script/Nix/tooling/unknown changes run all.
- `just gate --changed`: lint, affected tests incl. Rust journeys, tier-2 `journey-boot gate` for session changes (omit `--changed` for all). Docs-only `just check-docs`; `just check` as assigned.
- `just full`: normal gate, full-only journeys (`journey-boot gate --full-only`), then `vm-test`, sequentially. Guest/session changes need `just vm-test` before push. Without `/dev/kvm`, only boot proof; exit 0 with `REDUCED ... not a full pass` (read summary). [Docs gates](docs-maintenance.md#verification).
- Reuse evidence only for matching revision/conditions. Report commands, outcomes, SHA, evidence, unverified gates, blockers, approvals.

## Build profile
- Iteration (`just session`, `bench*`, `dmabuf-gpu-profile`, `share-real`, their `WM_BENCH_EXE` helpers): `bench-fast` inherits release, no LTO, 16 codegen units, incremental, line-table debug. `STILRA_BENCH_PROFILE` defaults bench-fast; exported by `.justfile`, read by `stilra-bench`/`scripts/dev/session`, passed through sandbox. Artifacts `.target/<profile>/`.
- Iterate/A-B within one profile. `STILRA_BENCH_PROFILE=release` for reported numbers, gates (`bench-gate`, `bench-round`), gains below ~5%, LTO-sensitive/non-CPU-frame measurements (startup/RAM). `just build`, Nix and shipping always release. Journeys use `flow`; lint, `cargo flow-test`, flow builds share artifacts per feature set (workspace vs `-p` distinct; clippy check metadata separate).
- If brief requests numbers, build release baseline before edits into `.target/base` (`STILRA_BENCH_PROFILE=release just bench-ram-snapshot .target/base`). `just bench-ram` = `journey-boot ram` (`libs/support/journey-boot/src/ram*.rs`); cannot boot = NOT MEASURED.

## Gate selection
Assigned gates first; [route](task-routing.md) extra applicable checks. Selection grants no authority and replaces no assigned gate.

## Independent acceptance
- Every merge (lead-authored too): lead reruns gates on staged squash (`scripts/dev/merge`), reviews diff against report: acceptance, omissions, test integrity, reuse, invariants. Author's results never count as acceptance.
- Security diff (privilege, auth, sandbox, lock, session, crypto, untrusted input, new IPC/protocol surface, secrets, agent-gating hooks/settings): fresh read-only reviewer (not author, worker model) before merge. Lead alone only for ≤~100 changed lines. Other diffs need no separate reviewer.
- Never weaken/rewrite tests/gates to pass. Rerun approved baseline changes. Missing evidence/review/approval blocks integration.
