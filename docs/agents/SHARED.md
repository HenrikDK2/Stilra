# Stilra agent rules

## Roles

Never switch roles, read another role's policy or docs/agents/README.md, or pass lead history to workers.

Everyone reads [owner rules](OWNER-RULES.md) first.

- `worker`: if launched as one; [worker policy](WORKER.md).
- `solo`: a small single-crate low-risk task. Work alone on a branch; report BLOCKED if it outgrows this.
- `lead`: otherwise; [lead policy](LEAD.md).

## Cloud host facts

- Run cargo and just only via `tools/scripts/dev/dev` (pinned rustc).
- Builds always use all cores; never limit jobs.
- Lavapipe: GPU, VRAM, latency are simulated A/B evidence via sim tools; absolute values need owner calibration.
- Stress auto-sizes to host RAM; `-- --quick` if one OOMs.
- bench-stress and stress-batch enable `test-switches`.

## Rules

Honor explicit stops; ambiguity pauses only the nearest disputed task. Ask your caller in batches; continue independent work.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Read new and changed sources. Add `--area ui` (visuals) or `--area performance` (optimization). Reuse [context](../development/context.md) via `--since` within this task only.

Follow [vision](../vision.md), [style](../development/coding-style.md) and contracts. Consolidate checks into journeys. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, [new UI from first use](../development/design.md#desktop-consistency).

Agents run no tests; staging [CI](../development/checks.md) tests everything, never await it. Before push, basic checks only: `cargo fmt` and `cargo check --all-targets` on touched crates, `just check-docs` for docs, and for optimizations `just opt-verify <changed paths>`, reported "unmeasured" (measurement is a separate haiku session per workload group). Never run `just health`, `just affected`, `just verdict`, `just gate`, `just check`, `just full`, nextest or baseline comparisons. `just stress` only for performance evidence. Never chase unrelated test failures. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Max 300 code lines per file; split by concern.

Work quietly; keep intent, scope, blockers, evidence, next steps.

`tools/scripts/dev/q [-s] CMD` runs CMD, logs all output and prints a bounded view (all if short or failing, else first and last 40 lines); `-s` prints exit code, last 5 lines (100 on failure) and the log path. To wait: run it with `run_in_background`, end the turn, resume on the completion notice.

Compact at 300,000 tokens or earlier; keep role and task state.
