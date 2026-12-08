# Shared verification

## Isolation
- Use private `scripts/dev/sandbox` sessions: no real display/input, network, builds or Nix inside tests; render nodes and read-only DRM/PCI sysfs allowed. Wait for readiness; unexpected warnings/errors fail.

## Interactions and regressions
- Verify affected real interactions, renderers, scales and journeys; synthetic clients only for inaccessible paths.
- For observable behavior changes, freeze a test-only checkpoint against the assigned base before product edits; verify red then green with identical approved tests. Use `just break-check` for failing-first coverage: only the intended journey assertion failure counts, not setup failure or panic. See [journey commands](../testing/journey.md#agent-quick-reference).

## Assigned gates
- Assigned gates: `just lint`, affected journeys, docs-only `just check-docs`, `just check` as assigned. Guest/session changes: `just vm-test` before push. [Docs gates](docs-maintenance.md#verification).
- Reuse evidence only when revision and conditions match. Report command, outcome, SHA, evidence, unverified gates, blockers and approvals.

## Build profile
- Iteration recipes (`just session`, `desktop`, `bench*`, `bench-tearing/planes/files`, `dmabuf-gpu-profile`, `share-real`, `scripts/bench/*` builds, the `WM_BENCH_EXE` helpers they build) use cargo profile `bench-fast` (inherits release; no LTO, 16 codegen units, incremental, line-table debug), set once by `STILRA_BENCH_PROFILE` (default `bench-fast`; exported by `.justfile`, read by `scripts/bench/bench_paths.py`, `scripts/dev/session` and passed through the sandbox). Artifacts land in `.target/<profile>/`.
- Incremental `wm` rebuild after a one-line change: `release` 152 s, `bench-fast` about 6 s, `flow` about 10 s (clean `-p wm -p wm-bench -p wm-wallpaper`: `bench-fast` 53 s, thin-LTO variant 75 s and 33 s incremental, so rejected).
- Fidelity (5120x1440, 6 pairs x 100 frames, wm CPU ms/frame, release vs `bench-fast`): software client-commit 5.15/5.09 (-1.3%), drag 2.52/2.66 (+5.3%); Vulkan (lavapipe) client-commit 41.9/40.7 (-2.9%), drag 34.3/36.1 (+5.0%); idle desktop (20 s, 3 windows) 0% CPU on both, wm PSS within 0.4%. Focus is sub-0.1 ms/frame and varies 2x between identical release runs, so it is not a profile signal; 5120x1440 focus cannot run on this 4-CPU VM (warm-up timeout) and was measured at 1920x1080.
- Use `bench-fast` to iterate and for A/B within one profile. Use `STILRA_BENCH_PROFILE=release` (`just build`, Nix and shipping are always release) for numbers you report, gates (`bench-gate`, `bench-round`), anything under about 5% and anything not measured in CPU-bound frame work (LTO-sensitive startup, RAM). Flow journeys keep the `flow` profile; lint, `cargo flow-test` and flow builds share artifacts per feature set (workspace vs `-p` builds are separate variants compiled once; clippy is separate check metadata).

## Gate selection
Use assignment gates first; [route](task-routing.md) additional applicable checks. Gate selection does not authorize actions or replace assigned gates.

## Independent acceptance
- Implementer runs local gates, never certifies acceptance. Lead arranges fresh reviewer and trusted isolated runner at candidate SHA, including lead-authored work. Require passing evidence and review of acceptance, omissions, test integrity, reuse and invariants. Never weaken/rewrite tests/gates to pass; approved baseline changes require rerun.
- Automate dispatch/handoff with the [protected verifier integration](agent-automation.md); until wired, lead performs independent checks through existing tools. Missing evidence, review or approval blocks integration; agent-authored claims are not proof.
