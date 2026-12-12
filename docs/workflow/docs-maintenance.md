# Documentation maintenance — lookup only

## Authority and lifecycle
Shared rules: safety; roles: workflow; approved assignment: scope; behavior: outcomes; architecture: ownership; journey `Meta`: tests. Source/tests show implementation. Report conflicts, evidence in commits/reports.

## Read and write budgets

**Rule for future documentation edits**
- Plain, short rules. No who/when tags; history in git (`check-docs`).
- One source per rule; link instead of repeating. Keep lasting facts not easily found in code/tests/contracts. Replace stale text; omit inventories/examples when source lookup suffices.
- Only AGENTS/role at startup; fetch affected sections as needed. Keep machine-read headings, IDs, links, exact values, precedence, failures and invariants. [Index](../context-index.json): `requires` always, `related` if affected; no contract prose.
- Use proven checks for mechanical rules. Keep judgment, safety and semantic invariants. No added mandatory docs or duplicate routing/state systems without evidence.
- Examples/logs/history outside mandatory context; search map entries. Check diff for repetition/growth; justify mandatory growth. Never trade quality for tokens.
- Paired pinned before/after tasks: UI, Files, compositor, security, Nix, performance; same model/effort, acceptance, gates. Compare tokens/cost per accepted task, first-call tokens, calls, rereads, retries, first-merge pass rate. Aim ≥30% less mandatory and ≥20% less cumulative input; no acceptance loss. Disclose missing telemetry; never claim equal quality without trials. [Routing budgets](task-routing.md#context-budget).

## Verification
- `just tool docs-context check`, `just check-docs`.
- Index/routing: also `just tool task-context check` and `cargo test -p stilra-dev` (context tests).
