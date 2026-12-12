# Documentation maintenance — lookup only

## Authority and lifecycle
Shared rules = safety; roles = workflow; approved assignment = scope; behavior = outcomes; architecture = ownership; journey `Meta` = tests. Source/tests show implementation; report conflicts. Evidence in commits/reports.

## Read and write budgets

**Rule for future documentation edits**
- Use plain, short, direct rules; no provenance tags (who/when). Git holds history; `check-docs` enforces.
- One canonical rule; link, don't repeat. Keep durable facts not cheaply inferred from code/tests/contracts. Replace obsolete prose; omit implementation inventories and examples when existing source lookup suffices.
- Mandatory context: AGENTS and role startup only; retrieve affected sections on demand. Preserve machine-read headings, IDs, links, exact values, precedence, failure paths and invariants. [Index](../context-index.json): `requires` unconditional, `related` conditional; no contract prose.
- Prefer verified checks for deterministic rules; never remove judgment, safety or semantic invariants. No new mandatory docs or parallel routing/state systems without evidence.
- Keep examples/logs/history out of mandatory context; search maps by entry. Review diff for redundancy and context growth; justify mandatory growth. Never trade quality for tokens.
- Paired pinned before/after tasks: UI, Files, compositor, security, Nix, performance; same model/effort, acceptance, gates. Compare tokens/cost per accepted task, first-call tokens, calls, rereads, retries, first-merge pass rate. Aim ≥30% less mandatory and ≥20% less cumulative input; no acceptance loss. Disclose missing telemetry; never claim equal quality without trials. [Routing budgets](task-routing.md#context-budget).

## Verification
- `just tool docs-context check`, `just check-docs`.
- Index/routing: also `just tool task-context check` and `cargo test -p stilra-dev` (context tests).
