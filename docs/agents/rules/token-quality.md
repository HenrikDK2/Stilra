# Token and quality rules

Save tokens and cut review rounds via routing, early design checks, masking, and deterministic verification.

## 1. Three-band cascade routing
- **Band 1 (`runner`, `scout`, `reviewer-docs`):** mechanical low-risk fixes (bounds/terminators/`EINTR`), post-ACCEPT rebases, clean merges, gate reruns, docs-only work (escalate to `worker` on non-trivial conflicts or failures).
- **Band 2 (`worker`, `worker-big`, `researcher`, `reviewer-light`):** standard bugs, performance, scoped cap/validation security fixes (paired with Band 3 `reviewer`), small reviews, non-security delta re-reviews (`reviewer-light`). Keep middle-model effort step-down rule.
- **Band 3 (`worker-top`, `reviewer`, `lead`):** complex security boundaries (`unsafe`/memory, auth/lock/firewall/privilege), concurrency/crafted-input/flaky-timing, security `reviewer` passes, takeovers after heavy findings or 2nd reject (after two top-tier rejects, rethink with `researcher`).

## 2. Two-step design gate & JSON ledger
For `worker-big`, `worker-top`, or multi-module/stateful branches, record a <=15-line contract via `bin/branch contract`. Code only after `lead` approves. Keep stop-and-wait gates for ambiguous or architectural changes; embed pre-approved contracts in briefs for verified root causes. Track state in `target/stilra/branch.json` (`bin/branch`).

## 3. Cache, masking & telemetry
- Keep static prompts (`shared.md`, `shared-shell.md`, role) first; never inject dates or hashes into system prompts.
- `.opencode/compact/` masks old bulky outputs in 5-turn cache-safe chunks (full text in `target/agent-records/`), breaks 3x failing loops, and logs metrics (`bin/branch metrics`).

## 4. Cheap verifiers & Rule of Two
- Pass `bin/pre-review` (`stilra-dev` checks + `bin/slowest`) plus `bin/mutate` before `reviewer`. Full suites run in `staging` CI.
- **Multi-branch hygiene:** warm one base build or share `sccache`/reflink-seeded `target/` across parallel worktrees. Verify base gate once per batch, list known env skips in briefs, and rebase onto `dev` via `git merge dev` or `git rebase --onto dev <base>`.
- **Rule of Two:** 1st reject -> log in [rejects](../checklists/rejects.md); 2nd -> enforce via lint, newtype, or test macro (`<quality-gates>`) and delete text rule.
