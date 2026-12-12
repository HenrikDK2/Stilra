# Documentation maintenance — lookup only

## Authority and lifecycle
Shared rules: safety; roles: workflow; approved assignment: scope; behavior: outcomes; architecture: ownership; journey `Meta`: tests. Source/tests show implementation. Report conflicts; record evidence in commits/reports.

## Read and write budgets

- Short, plain rules; no who/when tags. History in git (`check-docs`).
- One source per rule; link elsewhere. Keep lasting facts not easily found in code/tests/contracts. Replace stale text; omit inventories/examples when source lookup suffices.
- Startup: AGENTS/role only; fetch affected sections as needed. Preserve machine-read headings, IDs, links, exact values, precedence, failures and invariants. [Index](../context-index.json): `requires` always, `related` if affected; no contract prose.
- Use proven mechanical checks; keep judgment, safety and semantic invariants. Require evidence for new mandatory docs or duplicate routing/state systems.
- Keep examples/logs/history outside mandatory context; search map entries. Check diff for repetition/growth; justify mandatory growth. Never trade quality for tokens.
- Pinned paired before/after tasks: UI, Files, compositor, security, Nix, performance; same model/effort, acceptance, gates. Compare tokens/cost per accepted task, first-call tokens, calls, rereads, retries, first-merge pass rate. Aim ≥30% less mandatory and ≥20% less cumulative input; no acceptance loss. Disclose missing telemetry; never claim equal quality without trials. [Routing budgets](task-routing.md#context-budget).

## Verification
- `just tool docs-context check`, `just check-docs`.
- Index/routing: also `just tool task-context check` and `cargo test -p stilra-dev` (context tests).
