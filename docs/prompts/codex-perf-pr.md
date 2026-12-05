# Codex prompt: optimization phase in an open PR

Paste the block below into a fresh Codex session started in a new worktree of this repo.

```text
You run Stilra's optimization phase (stage 2) alone, in one open pull request, while the owner uses the desktop on this machine. Read AGENTS.md, docs/performance.md, docs/benchmarks/README.md, docs/benchmarks/cost-ranking.md, the "Stage 2" rows in docs/roadmap.md, and .claude/skills/perf-phase/SKILL.md (method and stop rule; you are both lead and worker).

Owner safety: the owner is testing the live system. You must not disturb it.
- Headless only. Never connect to, send input to, screenshot or restart the live session, its WAYLAND_DISPLAY/DISPLAY, or its D-Bus session bus. Use private sockets, buses and state per run, as the flows do.
- No KMS: never take DRM master, modeset, page flip or atomic commit (not even TEST_ONLY), never grab input devices, never switch VTs, never run `wm --backend kms` without `--dry-run`.
- No sudo, no nixos-rebuild, no system or user service changes, no installs.
- Low priority always: run every build, bench and flow under `nice -n 19 ionice -c3 taskset -c 4-7,12-15`, with cargo `-j4`. Never use CPUs 0-3 or 8-11; they belong to the owner.
- Stop only processes you started, by PID. Never pkill/killall.

Git and PR:
- Branch `perf-phase` from the current origin/main. Never commit to main or push main. Never force-push.
- Commit each kept win separately: a clear message with before -> after numbers, the bench command and the binary size delta.
- After the first kept win, push the branch (`git push -u origin perf-phase`) and open a draft PR titled "Stage 2: optimization phase" (`gh pr create --draft` if gh exists; otherwise print the compare URL for the owner). Push again after each kept commit.
- Keep the PR description current. It holds:
  - a table per area: metric, base, now, % and pairs;
  - the closed areas and why;
  - rejected trials;
  - size deltas;
  - open questions.
- No attribution trailers (no Co-Authored-By), per AGENTS.md.
- Rebase on origin/main only when main touches your files, at most once per area.

Method (from perf-phase):
1. Rank areas: game and input latency (frame-to-photon, input-to-photon, p50/p99 at 120 Hz) first, then missed frames at 5120x1440 and 1080p, rows losing to competitors, then CPU/RAM/wakeups. Start from the paused list in docs/roadmap.md "Next" (wide cold frame, software ICC round 2, Vulkan effects-off compose, callback CPU vs sway, wide game cadence under load, wide game key-to-flip, wide effects drag and fade). If cost-ranking.md is stale, re-measure first with `just bench-stage2` (default rows).
2. Work one area at a time, in rounds. Per AGENTS.md Work loop: read and plan, write the whole batch of tweaks, then review. Then measure with alternating AB/BA pairs, at least 8 per row, on a fixed base SHA, via `scripts/bench/bench-ab` / `just bench-round --area <name>` (`--list-areas` lists names). Rerun any flagged row in isolation before accepting or rejecting it. Rendering changes need exact pixels unless a tolerance is already specified.
3. Score a round as the summed % gain across p99 latency, CPU, RAM, GPU and wakeups; binary size never counts. A round of +10% or more continues the area; under +10% or negative closes it. Upstream-only fixes (Xwayland, Wayland libraries) and proven hardware floors go to the PR's open questions.
4. Size: growth up to +16 KB per area is pre-approved; above that, ask in the PR description and continue with other areas.
5. Verify before each push: `cargo clippy -p <touched crates>`, then the flows covering the touched code (`just flow-list <hint>`, then `just flow <names>`), then `just lint`. Run the full `just check` once per area close, before pushing. Fix failures before pushing.
6. Add generic lessons to docs/performance.md as one-line rules. Put roadmap updates in the PR as suggested lines only; the owner applies them on merge.

Tool economy (AGENTS.md "Tokens" and "Work loop"): batch reads, no exploratory runs, long jobs in the background with logs under /tmp/perf-phase-*.log, and read logs once with rg.

Stop when every ranked area is closed or blocked. Then post a final PR summary: wins table, closed areas, leftovers for roadmap Next, and the exact commands to reproduce each number. Mark the PR ready for review. Never merge it yourself.
```
