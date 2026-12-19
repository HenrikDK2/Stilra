# Token and quality rules

Save tokens and cut review rounds via smart routing, early design checks, quantized masking, and deterministic verification.

## 1. Three-band cascade routing
- **Band 1 (Cheapest — `runner`, `scout`, `reviewer-docs`):** mechanical edits, reruns, lookups, docs-only work, post-ACCEPT rebases, clean merges, gate reruns, and mechanical file splits/doc trims (escalate to `worker` only on non-trivial conflicts or code failures).
- **Band 2 (Middle — `worker` `#high`, `worker-big` `#xhigh`, `researcher`, `reviewer-light`):** standard code, multi-crate/design-heavy work, research, small reviews, and small non-security delta re-reviews (`reviewer-light`). If a provider lacks a middle model and falls back to top model, step Band 2 effort down (`#medium`, or `#low` for mechanical work) instead of running Band 2 at top `#high`.
- **Band 3 (Top — `worker-top`, `reviewer`, `lead`):** bypass Band 2 for concurrency, crafted-input, flaky-timing, or security work (avoid paying twice). Escalate after heavy findings or a 2nd reject; after two top-tier rejects, rethink with `researcher`.

## 2. Two-step design gate & JSON ledger
For `worker-big`, `worker-top`, or multi-crate/stateful branches, record a <=15-line contract via `bin/branch contract` (signatures, 3 failure modes, `bin/peek uses` siblings). Code only after `lead` approves. Keep branch state in `target/stilra/branch.json` (`bin/branch`) so context resets are lossless.

## 3. Cache, masking & telemetry
- Keep static prompts (`shared.md`, `shared-shell.md`, role prompt) first; never inject dates or hashes into system prompts.
- `.opencode/compact/` masks old bulky tool outputs in 5-turn cache-safe chunks (full text in `target/agent-records/`), breaks 3x failing loops, and logs metrics (`bin/branch metrics`).

## 4. Cheap verifiers & Rule of Two
- Pass `bin/pre-review` (`stilra-dev` checks + `bin/slowest`) plus `bin/mutate` before calling `reviewer`. Full suites run only in `staging` CI.
- **Multi-branch hygiene:** Verify `main` passes `bin/pre-review` once before rebasing a batch of branches. Use `git merge main` or `git rebase --onto main <base>` for branches with historical merges across renames.
- **Rule of Two:** 1st reject of a bug class -> log in [rejects](../checklists/rejects.md) or domain checklist; 2nd reject -> enforce via lint, newtype, or macro ([quality gates](../../development/quality-gates.md)) and delete the text rule.
