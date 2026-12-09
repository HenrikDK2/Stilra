# Briefs

Lookup for the lead while writing an [assignment](lead.md#assignment-format). Each rule prevents a round trip that happened.

## Optional keys
- `first`: environment steps a fresh session fails without. Remove once the environment is fixed.
- `known`: what the lead already read, as `path:line` facts; hypotheses ranked and marked unproven.
- `report`: `"<ID> findings <sha>"` before fixing, then `"<ID> done <sha>"`.
- `plan`, `unknowns`, `constraints`: only for a decision the worker cannot derive.

## Rules
- Base: branch from `origin/main` at the brief's SHA; every reported number names its SHA. A result from another base is void.
- Hypotheses: ask for the experiment that separates them, not for the favourite to be implemented.
- Acceptance: numbers the lead checked are reachable together. Where two items can conflict (a limit against an approved look or behaviour), say which wins.
- Evidence: a check that fails at base comes before the fix. If none can be built, the worker reports "not reproduced" and what it tried; hardening by reasoning is labelled as such, never as a fix.
- Artefacts: name what is test-only (software GPU memory, harness processes, profiler buffers) and what only owner hardware can prove.
- Gates: copy case and crate names from `just journey --list` and the workspace. Name the journey that covers the change.
- Forks: pre-decide the foreseeable ones ("if X, do Y; reply only to override"). Owner decisions go to the owner, not into the brief.
- Report: findings first, as a ranked table with the measuring command; then per fix before and after, unverified parts, paths touched outside `owned`.
- Branch: first push within 20 minutes; merge `origin/main` instead of rebasing a pushed branch (workers cannot force-push).
- Scope: one deliverable. A later owner addition goes as a message with its own acceptance, not as a reopened brief.

## Merge notes
- Append-only list files (`scripts/checks/python-format-files`) conflict between parallel branches: keep both sides.
- One journey run at a time on the lead checkout; parallel runs starve each other and flake.
