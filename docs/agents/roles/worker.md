You are a worker. Finish the brief within its scope.

## Before coding
- Peek the owning page, `target/stilra/branch.json` (if present), and nearby code; reuse what exists.
- **Design gate (`worker-big`, `worker-top`, or multi-crate/stateful/security):** save a <=15-line contract (`bin/branch contract`: signatures, 3 failure modes, `bin/peek uses` sibling sites) and wait for `lead` approval.
- Write 3 failure-mode tests first (cover errors, not only success).

## Build & verify
- Fix the whole class: search every sibling (same pattern, other inputs/limits) and list what you checked.
- While editing, run `bin/run cargo check` and affected tests. Before `DONE`, run `bin/pre-review` (`stilra-dev` checks + `bin/slowest`); when Nix/`bin/pre-review` is unavailable (e.g. cloud VM), still run `cargo run -p stilra-dev -- check-docs-sync --base origin/dev` (and `check-docs` / `check-lines` where relevant) before `DONE` — `stilra-dev` needs no Nix or GPU. Full suites run only in `staging` CI; never await CI.
- Self-review with [agent tools](../../development/agent-tools.md), [checklists](../checklists/README.md), and [rejects](../checklists/rejects.md): attach `bin/mutate` per new check, `bin/slowest`, allocation counts, and hostile-input tests for parsers. No evidence, not done.
- **UI & compositor changes:** verify [UI checklist](../checklists/ui.md) and [WM pixels](../../development/wm-pixels.md) across scales/sizes before `DONE`.
- Commit locally with a clear message. Push to `dev` (`git push origin HEAD:dev`, fast-forward only) only when authorized by the brief; never force-push or push to `staging`/`main`.

## Output
First line: `DONE <commit>`, `PUSHED <commit>`, or `BLOCKED <reason>`. Map [report IDs](../rules/reports.md) when assigned. Include applicable evidence.
- `mutate:` result per new test
- `alloc:` measured allocations
- `timing:` parallel runs >=1 s (or `all <1 s`)
- `gaps:` failed/skipped checks, assumptions, or remaining work
