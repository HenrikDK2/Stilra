# Shared verification

## Isolation
Private `scripts/dev/sandbox`: no real display/input, network, builds or Nix in tests. Render nodes/read-only DRM/PCI sysfs allowed. Wait until ready; unexpected warnings/errors fail.

## Interactions and regressions
- Check affected real interactions, renderers, scales, journeys; synthetic clients only for unreachable paths. [Test policy](../testing/policy.md#shape): real visible results, no synthetic layout assertions; inspect native shots.
- Observable change: freeze test-only checkpoint on assigned base before edits. Prove intended red on original defect (targeted product fault only if needed), then green with identical approved tests. Setup failure/panic is not red. [Journey commands](../testing/journey.md#agent-quick-reference).

## Test policy
- [Test policy](../testing/policy.md): named risks, no stored evidence, zero known-red, diagnostic reruns only, risk-based repeats.
- `just lint`: check-guards, check-quality, check-test-switches, check-crates, check-deps. [Conventions](../architecture/architecture.md#conventions): rule/reason/check; exceptions in `scripts/checks/`, enforced caps/baselines only shrink, crate size advisory.
- `check-packages` builds `wm` without `testing` to catch gated-module errors.

## Assigned gates
- `just verdict`: since green (`.target/verdict-green`); manifest/lockfile/build script/Nix/tooling/unknown changes run all.
- `just gate --changed`: lint, affected tests incl. Rust journeys, tier-2 `journey-boot gate` for session changes (omit --changed for all). Docs-only `just check-docs`; `just check` as assigned.
- `just full`: gate, full-only journeys (`journey-boot gate --full-only`), then vm-test, sequentially. Guest/session changes need `just vm-test` before push. Without /dev/kvm, boot proof only; exit 0 with `REDUCED ... not a full pass` (read summary). [Docs gates](docs-maintenance.md#verification).
- Evidence reuse: identical revision/conditions only. Report commands/results/SHA/evidence/gaps/blockers/approvals.

## Build profile
- Iteration (`just session`, bench*, dmabuf-gpu-profile, share-real, WM_BENCH_EXE helpers): bench-fast = release without LTO, 16 codegen units, incremental, line-table debug. STILRA_BENCH_PROFILE defaults bench-fast, exported by .justfile, read by stilra-bench/scripts/dev/session and passed through sandbox. Artifacts `.target/<profile>/`.
- Same profile for A/B. STILRA_BENCH_PROFILE=release for reported numbers, bench-gate/bench-round, gains below ~5%, LTO-sensitive/non-CPU-frame (startup/RAM). just build, Nix, shipping = release. Journeys = flow; lint/cargo flow-test/flow builds share artifacts by feature set (workspace vs -p distinct; clippy metadata separate).
- Requested numbers: before edits, build release baseline (`STILRA_BENCH_PROFILE=release just bench-ram-snapshot .target/base`). `just bench-ram` = journey-boot ram (libs/support/journey-boot/src/ram*.rs); can't boot = NOT MEASURED.

## Gate selection
Assigned gates first; [route](task-routing.md) adds applicable checks, never authority or replacements.

## Independent acceptance
- Every merge, incl. lead's: lead reruns gates on staged squash (scripts/dev/merge), reviews diff/report for acceptance, gaps, test integrity, reuse/invariants. Author's results never count as acceptance.
- Security diff (privilege, auth, sandbox, lock, session, crypto, untrusted input, new IPC/protocol surface, secrets, agent-gating hooks/settings): fresh read-only reviewer (not author, worker model) before merge; lead alone only ≤~100 changed lines. Other diffs need no separate reviewer.
- Never weaken/rewrite tests/gates to pass. Owner-approved policy changes separate from product fixes; rerun approved baseline changes. Missing evidence/review/approval blocks integration.
