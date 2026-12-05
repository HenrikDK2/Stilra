# Codex cloud prompt: optimization phase in a PR

Start a Codex cloud task on the GitHub repo (branch `main`) and paste the block below. The task runs entirely in the cloud container and delivers a pull request; nothing runs on the owner's machine.

Environment (Codex → Environments → this repo → Edit). Turn internet access on for setup, and paste this into "Setup script". It only runs when the container is created; after editing, start a new task (not a retry). The agent phase may be offline, so the script also prefetches everything:

```sh
set -eux
if ! command -v nix >/dev/null 2>&1 && [ ! -e /nix/var/nix/profiles/default/bin/nix ]; then
  curl -fsSL https://install.determinate.systems/nix -o /tmp/nix-installer
  sh /tmp/nix-installer install linux --no-confirm --init none \
    --extra-conf "sandbox = false" --extra-conf "filter-syscalls = false"
fi
# Make nix visible to every later shell, including the agent's.
ln -sf /nix/var/nix/profiles/default/bin/* /usr/local/bin/
echo '. /nix/var/nix/profiles/default/etc/profile.d/nix-daemon.sh' > /etc/profile.d/nix.sh
nix --version
# Warm the dev shell, Cargo dependencies and one flow build while internet is on.
nix develop -c true
nix develop -c cargo fetch --locked
nix develop -c just build-dev
```

The first line of the task log should show `nix --version`. If setup fails, the task log names the failing line.

Prompt:

```text
You lead Stilra's optimization phase (stage 2) in this cloud container with Sol subagents and deliver the result as one pull request. Read AGENTS.md, docs/performance.md, docs/benchmarks/README.md, docs/benchmarks/cost-ranking.md, the "Stage 2" rows in docs/roadmap.md, and .claude/skills/perf-phase/SKILL.md (method and stop rule). AGENTS.md rules apply except where this prompt overrides them for the cloud.

Environment:
- Prefix commands with `nix develop -c` (AGENTS.md "Commands"). If nix is missing, source /nix/var/nix/profiles/default/etc/profile.d/nix-daemon.sh. If the dev shell can't build, stop and report the exact error in the PR.
- No GPU, display, DRM or input devices exist here. Run everything headless with the software renderer, the way the flows do. Skip Vulkan-only and KMS rows; list them in the PR under "needs owner hardware".
- Cloud vCPUs are shared and noisy. Record `nproc`, the CPU model and the thread setup next to every number. Pin each measured run with `taskset -c` to a fixed CPU set, the same set for A and B. Alternating AB/BA pairs, at least 8 per row (12 for rows under 1 ms). Treat a row as real only if its direction holds in an isolated rerun.
- No network in tests (AGENTS.md "Tests").

Team: you are the lead. You plan, merge and report; subagents do the area work.
- Spawn one Codex subagent per ranked area on model gpt-6.2-sol (Sol), reasoning medium, with full access inside this container. Run several in parallel; cap the count at nproc / 2 so each owns at least 2 vCPUs.
- Each subagent gets its own git worktree (`git worktree add ../perf-<area> -b perf-<area> perf-phase`) and its own `CARGO_TARGET_DIR` inside that worktree. Seed it from the lead's warm target with `cp -a --reflink=auto`. Never share a worktree or target dir.
- Give each subagent a disjoint CPU set and tell it to pin every build, bench and flow to that set with `taskset -c`. Benches compare only within one subagent's set.
- Brief each subagent with:
  - the area, metric and baseline;
  - owned paths and the files to read;
  - the Method steps below;
  - its CPU set and worktree path;
  - this handoff format: SHA, before/after table, round score, rejected trials, size delta, and the commands to reproduce.
  Subagents message only for a decision, a blocker or the final handoff.
- When a subagent hands off, merge its branch into `perf-phase` yourself (`git merge --no-ff perf-<area>`), then run that area's flows plus `just lint` on perf-phase. Then send the subagent its next round (score ≥ +10%) or close the area and give its CPUs to the next ranked area with a new subagent. Remove closed worktrees.
- Two subagents must not edit the same files. If areas overlap, run them one after the other.

Git and PR:
- The lead works on branch `perf-phase` from main and integrates subagent branches into it. Each kept win stays a separate commit, with before -> after numbers, the bench command, nproc/CPU and the binary size delta in the message. No attribution trailers (no Co-Authored-By).
- Deliver one pull request titled "Stage 2: optimization phase". Its description holds:
  - a table per area: metric, base, now, %, pairs and CPU setup;
  - the closed areas and why;
  - rejected trials;
  - size deltas;
  - rows that need owner hardware (Vulkan, KMS, real 120 Hz timing);
  - suggested docs/roadmap.md lines (the owner applies them on merge).
- Never push to main.

Method (from perf-phase):
1. Rank areas: game and input latency (frame-to-photon, input-to-photon, p50/p99) first, then missed frames at 5120x1440 and 1080p, rows losing to competitors, then CPU/RAM/wakeups. Start from the paused list in docs/roadmap.md "Next" (wide cold frame, software ICC round 2, callback CPU vs sway, wide game cadence under load, wide game key-to-flip, wide effects drag and fade; Vulkan effects-off compose needs hardware). If cost-ranking.md doesn't match this machine, take a fresh baseline first with `just bench-stage2` (default rows) and compare only within this container.
2. Each subagent works its area in rounds. Per AGENTS.md Work loop: read and plan, write the whole batch of tweaks, then review. Then measure on a fixed base SHA with `scripts/bench/bench-ab` / `just bench-round --area <name>` (`--list-areas` lists names). Rendering changes need exact pixels unless a tolerance is already specified.
3. Score a round as the summed % gain across p99 latency, CPU, RAM and wakeups; binary size never counts. A round of +10% or more continues the area; under +10% or negative closes it. Upstream-only fixes (Xwayland, Wayland libraries) and hardware floors go to the PR's open questions.
4. Size: growth up to +16 KB per area is pre-approved; above that, keep the change only if the win is large, and flag it in the PR.
5. Verify each kept commit: `cargo clippy -p <touched crates>`, then the flows covering the touched code (`just flow-list <hint>`, then `just flow <names>`), then `just lint`. Run the full `just check` once before opening the PR and once after the final commit. If a flow fails only on its time budget, retry it once with WM_FLOW_BUDGET_SCALE=4 (shared vCPUs); report any repeat.
6. Add generic lessons to docs/performance.md as one-line rules.

Tool economy (AGENTS.md "Tokens"): batch reads, no exploratory runs, long jobs in the background with logs under /tmp/perf-phase-*.log, and read logs once with rg.

Finish when every ranked area that runs in the cloud is closed or blocked. The final PR description gives the wins table, closed areas, hardware-only leftovers and the exact commands to reproduce each number.
```
