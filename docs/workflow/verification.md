# Shared verification

## Isolation
- Use private `scripts/dev/sandbox` sessions: no real display/input, network, builds or Nix inside tests; render nodes and read-only DRM/PCI sysfs allowed. Wait for readiness; unexpected warnings/errors fail.

## Interactions and regressions
- Verify affected real interactions, renderers, scales and journeys; synthetic clients only for inaccessible paths.
- Behavior is tested by journey flows: real user interactions end to end (input → visible result) in [journeys](../testing/journey.md). Unit tests exist only for what no interaction can reach (hostile/malformed input, overflow, limits, races, error paths), and must test edge cases, not restate current behavior. No synthetic checks of layout, constants or values (e.g. "padding is symmetric", "arrow points left"); verify visuals with shots.
- For observable behavior changes, freeze a test-only checkpoint against the assigned base before product edits; verify red then green with identical approved tests. Use `just break-check` for failing-first coverage: only the intended journey assertion failure counts, not setup failure or panic. See [journey commands](../testing/journey.md#agent-quick-reference).

## Assigned gates
- Assigned gates: `just gate --changed` (lint, affected tests and journeys; drop `--changed` for everything), docs-only `just check-docs`, `just check` as assigned. Guest/session changes: `just vm-test` before push. [Docs gates](docs-maintenance.md#verification).
- Reuse evidence only when revision and conditions match. Report command, outcome, SHA, evidence, unverified gates, blockers and approvals.

## Build profile
- Iteration recipes (`just session`, `desktop`, `bench*`, `bench-tearing/planes/files`, `dmabuf-gpu-profile`, `share-real`, `scripts/bench/*` builds, the `WM_BENCH_EXE` helpers they build) use cargo profile `bench-fast` (inherits release; no LTO, 16 codegen units, incremental, line-table debug), set once by `STILRA_BENCH_PROFILE` (default `bench-fast`; exported by `.justfile`, read by `scripts/bench/bench_paths.py`, `scripts/dev/session` and passed through the sandbox). Artifacts land in `.target/<profile>/`.
- Use `bench-fast` to iterate and for A/B within one profile. Use `STILRA_BENCH_PROFILE=release` (`just build`, Nix and shipping are always release) for numbers you report, gates (`bench-gate`, `bench-round`), anything under about 5% and anything not measured in CPU-bound frame work (LTO-sensitive startup, RAM). Flow journeys keep the `flow` profile; lint, `cargo flow-test` and flow builds share artifacts per feature set (workspace vs `-p` builds are separate variants compiled once; clippy is separate check metadata).

## Gate selection
Use assignment gates first; [route](task-routing.md) additional applicable checks. Gate selection does not authorize actions or replace assigned gates.

## Independent acceptance
- Implementer runs local gates, never certifies acceptance. Lead arranges fresh reviewer and trusted isolated runner at candidate SHA, including lead-authored work. Require passing evidence and review of acceptance, omissions, test integrity, reuse and invariants. Never weaken/rewrite tests/gates to pass; approved baseline changes require rerun.
- Lead acceptance: fetch the worker branch at the reported SHA, read the handoff commit body, rerun `just gate --changed --no-cache` on the merged tree, review the diff. Missing evidence, review or approval blocks integration; agent-authored claims are not proof.
