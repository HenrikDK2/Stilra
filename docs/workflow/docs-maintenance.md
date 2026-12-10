# Documentation maintenance — lookup only

## Authority and lifecycle
Shared instructions govern safety; roles govern workflow; approved assignments govern scope; behavior governs outcomes; architecture governs ownership; journey case `Meta` entries govern tests. Source/tests show implementation; report conflicts. Evidence belongs in commits/reports.

## Read and write budgets

**Rule for future documentation edits**
- State rules directly; no parenthetical provenance tags naming who asked or when. History lives in git; `check-docs` enforces.
- Add only durable, task-relevant facts not cheaply inferred from code/tests/contracts. Replace obsolete text; edit canonical sections, link instead of duplicating.
- Minimize mandatory context. Keep details in searchable lookup sections; preserve machine-read headings, IDs, links and contracts. Update [index](../context-index.json) only as needed; `requires` means unconditional, `related` conditional. No contract prose in metadata.
- Prefer existing checks over prose for deterministic rules; remove rules only after enforcement is verified. Preserve judgment, safety and semantic invariants. No new mandatory docs or parallel routing/state systems without demonstrated need.
- Keep examples, logs and history out of mandatory context. Search maps by entry; never load whole maps by default. Review diff for redundancy/context growth; justify mandatory growth. Never sacrifice invariants for tokens.
- Compare representative bug/performance/feature tasks on pinned revisions with matching gates/model; measure tokens per accepted task, retries and reads. Report missing telemetry. [Routing budgets](task-routing.md#context-budget).

## Verification
- Run `python3 scripts/checks/docs-context.py check` and `just check-docs`.
- Index/routing: also `python3 scripts/checks/task-context.py check` and `python3 scripts/checks/test-task-context.py`.
