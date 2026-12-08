# Shared verification

## Isolation
- Use private `scripts/dev/sandbox` sessions: no real display/input, network, builds or Nix inside tests; render nodes and read-only DRM/PCI sysfs allowed. Wait for readiness; unexpected warnings/errors fail.

## Interactions and regressions
- Verify affected real interactions, renderers, scales and journeys; synthetic clients only for inaccessible paths.
- For observable behavior changes, freeze a test-only checkpoint against the assigned base before product edits; verify red then green with identical approved tests. Use `just break-check` for failing-first coverage: only the intended journey assertion failure counts, not setup failure or panic. See [journey commands](../testing/journey.md#agent-quick-reference).

## Assigned gates
- Assigned gates: `just lint`, affected journeys, docs-only `just check-docs`, `just check` as assigned. Guest/session changes: `just vm-test` before push. [Docs gates](docs-maintenance.md#verification).
- Reuse evidence only when revision and conditions match. Report command, outcome, SHA, evidence, unverified gates, blockers and approvals.

## Gate selection
Use assignment gates first; [route](task-routing.md) additional applicable checks. Gate selection does not authorize actions or replace assigned gates.

## Independent acceptance
- Implementer runs local gates, never certifies acceptance. Lead arranges fresh reviewer and trusted isolated runner at candidate SHA, including lead-authored work. Require passing evidence and review of acceptance, omissions, test integrity, reuse and invariants. Never weaken/rewrite tests/gates to pass; approved baseline changes require rerun.
- Automate dispatch/handoff with the [protected verifier integration](agent-automation.md); until wired, lead performs independent checks through existing tools. Missing evidence, review or approval blocks integration; agent-authored claims are not proof.
