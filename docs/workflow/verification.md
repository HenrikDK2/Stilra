# Shared verification

## Isolation
- Use private `scripts/dev/sandbox` sessions: no real display/input, network, builds or Nix inside tests; render nodes and read-only DRM/PCI sysfs allowed. Wait for readiness; unexpected warnings/errors fail.

## Interactions and regressions
- Verify affected real interactions, renderers, scales and journeys; synthetic clients only for inaccessible paths.
- Behavior is tested by journey flows: real user interactions end to end (input → visible result) in [journeys](../testing/journey.md). Unit tests exist only for what no interaction can reach (hostile/malformed input, overflow, limits, races, error paths), and must test edge cases, not restate current behavior. No synthetic checks of layout, constants or values (e.g. "padding is symmetric", "arrow points left"); verify visuals with shots.
- For observable behavior changes, freeze a test-only checkpoint against the assigned base before product edits; verify red then green with identical approved tests. Plant the product fault by hand for failing-first coverage: only the intended journey assertion failure counts, not setup failure or panic. See [journey commands](../testing/journey.md#agent-quick-reference).

## Test policy
- A test names its risk: a journey case sets `Meta.risk` (the failure it catches, a sentence); a `#[test]` fn name states the behaviour (two words or more, never `works`).
- Behaviour is tested through harness cases; unit tests only where no interaction reaches.
- Nothing visual or recorded is stored in git: frames go to `<target>/journey-shots/`, never images, frame dumps, `.trace` or profile bundles. Plans and decisions live in `.agents/`.
- Guard rails run in `just lint` (`check-guards`, `check-quality`, `check-test-switches`, `check-crates`, `check-deps`): crate size ceiling 25000 lines, unsafe only in `libs/platform/sys*`, Unix sockets only via `private_socket`, no new `Result<_, String>` in public product fns, no stored evidence. Each exception is named with a reason in `scripts/checks/`; caps and baselines only go down.
- `check-packages` builds `wm` without `testing`, so a gated module cannot break the product build unnoticed.

## Assigned gates
- Assigned gates: `just gate --changed` (lint, affected tests incl. Rust journey cases, tier-2 `journey-boot gate` when session code changed; drop `--changed` for everything), docs-only `just check-docs`, `just check` as assigned. Guest/session changes: `just vm-test` before push. [Docs gates](docs-maintenance.md#verification).
- Reuse evidence only when revision and conditions match. Report command, outcome, SHA, evidence, unverified gates, blockers and approvals.

## Build profile
- Iteration recipes (`just session`, `desktop`, `bench*`, `bench-tearing/planes/files`, `dmabuf-gpu-profile`, `share-real`, `scripts/bench/*` builds, the `WM_BENCH_EXE` helpers they build) use cargo profile `bench-fast` (inherits release; no LTO, 16 codegen units, incremental, line-table debug), set once by `STILRA_BENCH_PROFILE` (default `bench-fast`; exported by `.justfile`, read by `scripts/bench/bench_paths.py`, `scripts/dev/session` and passed through the sandbox). Artifacts land in `.target/<profile>/`.
- Use `bench-fast` to iterate and for A/B within one profile. Use `STILRA_BENCH_PROFILE=release` (`just build`, Nix and shipping are always release) for numbers you report, gates (`bench-gate`, `bench-round`), anything under about 5% and anything not measured in CPU-bound frame work (LTO-sensitive startup, RAM). Flow journeys keep the `flow` profile; lint, `cargo flow-test` and flow builds share artifacts per feature set (workspace vs `-p` builds are separate variants compiled once; clippy is separate check metadata).
- Before/after numbers: at the base, before edits, build release baselines into `.target/base` (`STILRA_BENCH_PROFILE=release just bench-ram-snapshot .target/base`; `just bench-ram` is `journey-boot ram` (libs/support/journey-boot/src/ram*.rs), states it cannot boot print as NOT MEASURED); skip unless the brief asks for numbers.

## Gate selection
Use assignment gates first; [route](task-routing.md) additional applicable checks. Gate selection does not authorize actions or replace assigned gates.

## Independent acceptance
- Every merge, lead-authored work included: the lead re-runs the gates on the staged squash (`scripts/dev/merge`) and reads the diff against the handoff report (acceptance, omissions, test integrity, reuse, invariants). The author's own gate results never count as acceptance.
- Security-relevant diff (privilege, auth, sandbox, lock, session, crypto, untrusted input, new IPC or protocol surface, secrets, hooks/settings that gate agents): additionally a fresh read-only reviewer session (not the author, worker model) before merge. The lead may review it alone only when the diff is at most ~100 changed lines. Other diffs need no separate reviewer.
- Never weaken or rewrite tests/gates to pass; approved baseline changes require a rerun. Missing evidence, review or approval blocks integration.
