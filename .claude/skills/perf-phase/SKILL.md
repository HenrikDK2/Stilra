---
name: perf-phase
description: Performance phase (stage 2 method). Owner says "run the performance phase" or "/perf-phase [area]". Lead picks the top-cost areas, asks how many agents, spawns one paired-measurement optimization agent per area, merges wins, applies the 5% round stop rule (binary size never counts) and keeps the roadmap current.
---

# Performance phase

Goal: the fastest compositor with every feature on. Games and input latency come first (frame-to-photon, input-to-photon, p50 and p99, at 120 Hz); they must never cost fps. The frame budget is an alarm, not a target. Rules: [performance](../../../docs/performance.md), [benchmarks](../../../docs/benchmarks/README.md), and Stage 2 in [roadmap](../../../docs/roadmap.md).

## Lead steps

1. **Rank.** Read the roadmap Now/Next lists and `docs/benchmarks/cost-ranking.md`. Pick candidate areas in this order:
   - game and input latency;
   - missed frames at 5120x1440 and at 1080p;
   - losing rows against competitors;
   - CPU, RAM, wakeups.
   First slice while roadmap Next lists it: make `just vm-test` pass (correctness, not scored).
   Skip closed areas unless new data reopens them. If the ranking is stale (many merges since it was made), the first area is a re-measure slice.
2. **Ask** the owner how many agents (AskUserQuestion). Offer counts up to the free CPU pairs, recommend one per ranked area, and list the areas each count covers. Wait for the answer.
3. **Spawn** one Codex agent per area: `codex/gpt-6.2-sol`, settings `{thinkingOptionId: medium, modeId: full-access}`. Each gets its own worktree branch `s2-<area>` from the main tip and its own CPU pair from 1,9 / 2,10 / 3,11 / 4,12 / 5,13 / 6,14 / 7,15. Never 0,8. Pass `notifyOnFinish: false` on every later `send_agent_prompt`.
4. **Approve sizes.** Binary growth is pre-approved up to +16 KB per slice when the gate is otherwise clean. Report the size, record it in the commit and ask only above the allowance. Size never counts toward the stop rule.
5. **Hold or merge.**
   - Hold if any flagged row is unexplained. The agent reruns it with 8 or more isolated pairs: noise reverses, a real cost gets fixed.
   - To merge: pin the SHA as `<branch>-a`, then run `scripts/dev/lead-merge <branch>-a` in the background. One check at a time. Never commit on main while a check runs.
   - After the merge: archive the agent (or send its next round), `git worktree prune`, delete the branches.
6. **Next round or close.**
   - Round of +5% or more: the same agent continues the area on the same branch, rebased. Each new round starts with fresh research like round 1.
   - Under +5%: the area is closed, and its leftovers go to roadmap Next.
   - Each freed CPU pair takes the next ranked area. A new area always gets a new agent.
7. **Roadmap.** Update it once per wave of merges, never during a check: a Done line with the key before -> after numbers and the size, and Now/Next rows. Keep the lead-state memory current.

## Agent brief template

> Work loop brief fields: `<owned paths; exact spec headings; caller entry points; journey steps or docs check>`.
>
> Stage 2 optimization, area `<area>`, branch `s2-<area>` from `<main sha>`. Follow AGENTS.md and docs/performance.md. Context: `<baseline numbers, earlier rounds and their commits, files and benches to read>`. Goal: `<metric and target>`, with exact pixels where rendering is involved and no regression in other renderers or idle.
> Method:
> - Profile first (owner rule, no guessing): before every round, capture a `WM_PROFILE` trace of the target scenario, plus the owner's live `stilra-profile` dump when one exists. Each trial must name the trace span it attacks and that span's measured share of the frame or CPU. If no span holds at least 10% of the cost, do not trial it; pick the next ranked cost. If profiling cannot explain a measured slowdown (missing spans, unattributed time), improve the profiler first until it does, then optimize. The handoff lists span shares before and after.
> - Research first, before any edit and again at the start of every round: read docs/performance.md, then web-search proven techniques for this area (compositors such as wlroots, KWin, Mutter, Hyprland, gamescope; Mesa/Vulkan/kernel docs; papers). Pick trial candidates from that list. Every round tries at least 3 distinct optimizations together; keep each winner, drop each loser.
> - Measure on a fixed base SHA. Use alternating AB/BA pairs, at least 8 per row, pinned with `taskset -c <pair>`. Never 0,8.
> - Smoke-test edited scenarios first.
> - Count idle only after the session settles.
> - State the CPU and thread setup next to every number, so baselines stay comparable.
> - Rerun any flagged row in isolation before accepting or rejecting it.
> - Pass `--area <name>` to `just bench-stage2`, `just bench-gate`, `just bench-round` and `scripts/bench/bench-ab`. Use `--list-areas` for names and `--full` for expanded capture. Binary size is reported but never counted. Growth up to +16 KB is pre-approved when the gate is clean; ask above that.
> Use the lead’s agent ID and server ID from the brief.
> Call Paseo `send_agent_prompt` with `{agentId: "<lead agent ID>", prompt: "<message>", notifyOnFinish: false}`.
> Include `serverId: "<lead server ID>"` if the lead is on another host; include the SHA in the final handoff.
> Handoff: SHA, researched techniques with sources (tried / skipped and why), before/after table, round score, rejected trials, entry points and commands, and a `roadmap:` line. Put size and numbers in each kept commit. Merge generic lessons into docs/performance.md as one-line rules.
## Stop rule (owner)

- **Scoring:** work each area in rounds of at least 3 distinct optimizations. The score is the summed % gain against the round start across latency (p99), CPU, RAM, GPU and wakeups, from `bench-round`. Binary size never counts.
- **Cross-cutting areas** (RAM, startup, CPU, energy/wakeups): first list every component: wm (each renderer, idle and loaded, narrow and wide), Xwayland, panel, files, greeter, lock, screenshot, portal, wallpaper, polkit/NM agent, notifications, OSD, services. Measure each one and rank by cost. A round under 5% moves the agent on to the next-ranked component; it does not close the area. The area closes only when every component has been measured and its top costs tried, and no component has a round of 5% or more left. Single-topic areas (for example wide drag blur) use the normal closing rule below.
- **Closing:** a round under 5% closes the area. A negative round also closes it, even when one row improved a lot. Report both.
- **Exclusions:** rows at a proven hardware floor, and changes that need upstream projects (Xwayland, the Wayland libraries). Those go to roadmap Next as upstream items.
