---
name: tooling-speed
description: Tooling speed phase. Owner says "run the tooling speed phase" or "/tooling-speed [tool]". Like the performance phase, but it speeds up internal tools (just check/lint/test/build/flow, bench scripts, lead-merge, dev read helpers, hooks) without losing coverage. Lead asks how many agents and spawns one paired-measurement agent per tool area.
---

# Tooling speed phase

Goal: faster internal tools with identical results. Every check, lint rule, flow and assertion still runs and still catches the same failures. Faster agent loops mean less waiting and fewer tokens.

## Tool areas (rank by wall time × runs per day)

| Area | Entry points |
| --- | --- |
| Full gate | `just check` / `check-local`, `scripts/dev/lead-merge` |
| Lint | `just lint` (scoped fixes, policy, Clippy), read-only gate lint stages, `scripts/checks/*.py` |
| Flows and tests | `just test`, `smoke`, `gpu-flow`, `workspace-tests`, `flow-tools`, `just flow <name>`, `scripts/flows/`, the flow runner and its fixtures |
| Builds | `just build`, `build-dev`, release profile, cargo incremental/codegen settings, `nix develop` startup |
| Benchmarks | `just bench`, `bench-stage2`, `bench-gate`, `bench-round`, `scripts/bench/*` (setup, warmup, session start) |
| Dev helpers and hooks | `just read/outline/show/section/review` (`scripts/dev/*`), `scripts/hooks/token-guard.py`, `no-heredoc-patch.py`, `commit-msg` |

## Lead steps

1. **Rank.** If no fresh numbers exist, the first agent is a measure-only slice. It times each entry point (warm and cold cache, 5 runs or more), ranks wall time × runs per day (use agent session logs for run counts), and lists the top costs inside each tool.
2. **Ask** the owner how many agents (AskUserQuestion). Offer up to the free CPU pairs, recommend one per ranked area, and list which areas each count covers. Wait for the answer.
3. **Spawn** one Codex agent per area: `codex/gpt-6.2-sol`, settings `{thinkingOptionId: medium, modeId: full-access}`. Branch `tool-<area>` from the main tip. Each gets its own CPU pair, never 0,8. Agents that edit the same files (`.justfile`, shared flow runner) are serialized or given disjoint owners. Pass `notifyOnFinish: false` on later sends.
4. **Merge.** Pin the SHA, then run `scripts/dev/lead-merge`, one at a time. The merge check itself proves nothing was lost: same flow count, all lints green. Compare the reported flow and test counts to main before merging.
5. **Next round or close.**
   - The round score is the summed % wall-time gain across the area's entry points, plus CPU time and peak RSS where relevant.
   - +10% or more: the same agent goes on.
   - Under 10%: the area is closed.
   - Freed pairs take the next area.
6. **Roadmap.** Done lines carry the before -> after wall times. Leftovers go to Next. Update the lead-state memory.

## Agent brief template

> Work loop brief fields: `<owned paths; exact spec headings; named flows or docs check>`.
>
> Tooling speed, area `<area>`, branch `tool-<area>` from `<main sha>`. Follow AGENTS.md. Entry points: `<list>`. Baseline: `<numbers or "measure first">`.
> Goal: cut wall time (then CPU and peak RSS) with identical coverage. Same flows, tests, lint rules and assertions; the same failures still caught; no new sleeps, retries or polling; flow timing budgets untouched.
> Ideas to test, keeping only wins:
> - remove duplicate work across recipes (building twice, re-running the same check);
> - reuse built artifacts and session fixtures;
> - more parallelism where results are independent;
> - incremental or cached steps keyed by content hash;
> - faster startup for Python and nix;
> - avoid full rebuilds from env or flag drift;
> - narrower file scans in lint.
> Method:
> - Batch every speedup first, no runs in between (AGENTS.md Work loop).
> - Fixed base SHA, alternating AB/BA runs, 3 pairs per changed stage (never whole-gate pairs), warm and cold where the cache matters. Reuse existing logs for the baseline.
> - No own full `just check`; the lead batch-merges tooling branches under one gate.
> - Pin with `taskset -c <pair>` and limit cargo and test jobs to that pair, so pairs compare.
> - Report wall p50 and max, CPU time and peak RSS.
> - Put size and numbers in the commit message. Merge generic lessons into docs/performance.md as one-line rules.
> - Prove identical coverage: flow, test and lint counts before and after, plus one deliberately broken input still failing.
> Deps rule: workspace crates plus `wayland-*` only; tooling stays Python stdlib, just and nix.
> Messages: none for progress. Message the lead only for a decision or blocker, or with one final handoff.
> Use the lead’s agent ID and server ID from the brief.
> Call Paseo `send_agent_prompt` with `{agentId: "<lead agent ID>", prompt: "<message>", notifyOnFinish: false}`.
> Include `serverId: "<lead server ID>"` if the lead is on another host; include the SHA in the final handoff.
> Handoff: SHA, before/after table, round score, coverage proof, rejected trials, and a `roadmap:` line. Headless only: never the live session, no KMS.
