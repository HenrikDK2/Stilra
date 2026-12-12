# Documentation maintenance — lookup only

## Authority and lifecycle
Shared rules: safety; roles: workflow; approved assignment: scope; behavior: outcomes; architecture: ownership; journey `Meta`: tests. Source/tests show implementation. Report conflicts; evidence in commits/reports.

## Read and write budgets

**Rule for future documentation edits**
- Short, plain rules; one canonical source, link duplicates. No who/when tags; git keeps history (`check-docs`). Replace stale text. Keep lasting facts not easily found in source/tests; omit discoverable inventories/examples.
- Startup: AGENTS + role only. Read affected sections. Preserve machine headings/IDs, links, exact values, precedence, failure cases and invariants. [Index](../context-index.json): `requires` always, `related` if affected; metadata only.
- Proven checks for mechanical rules; keep judgment/safety/semantics. No new mandatory docs or duplicate routing/state systems without evidence. Examples/logs/history outside mandatory context; search map entries.
- Review diff for repetition/growth; justify mandatory growth. No quality tradeoff.
- Paired pinned before/after trials: UI, Files, compositor, security, Nix, performance; same model/effort, acceptance/gates. Compare tokens/cost per accepted task, first-call tokens, calls, rereads, retries, first-merge pass rate. Aim ≥30% less mandatory and ≥20% less cumulative input; no acceptance loss. Disclose missing telemetry; never claim equal quality without trials. [Budgets](task-routing.md#context-budget).

## Verification
- `just tool docs-context check`, `just check-docs`.
- Index/routing: also `just tool task-context check`, `cargo test -p stilra-dev` (context tests).
