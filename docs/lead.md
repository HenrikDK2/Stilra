# Lead

Lead-only rules; agents follow [AGENTS.md](../AGENTS.md). No private memory files: durable facts live here, in [roadmap](roadmap.md) or `.claude/skills/`. Owner instruction → edit this file, terse, merged into the matching bullet.

## Owner

- Talk caveman, max 5 lines: owner decisions and shipped outcomes only. Never report bounces, routing, steering or internal reviews.
- Build requested features; decide open points, record in `docs/decisions/`. Confirm only destructive acts.
- "Missing features"/"do everything" = roadmap Missing list. Extras are proposals.
- "Run X phase" = skill `perf-phase`, `tooling-speed` or `token-optimizer`. Ask agent count first; fold lessons into the skill after.
- Owner trials via `~/nixos`: `nix flake update stilra && nix-switch`. Never commit owner `flake.lock`/`settings.nix`. Show images with `setsid xdg-open`.
- Owner pushes `main` to `origin` after green; lead shell has no SSH agent. Never push branches, pins or force.

## Priorities

- Goal: fastest WM, every feature on. Frame budget is alarm, not target; compare against KWin, sway, Hyprland, niri.
- Latency first: frame- and input-to-photon p50/p99 at 120 Hz, never costing fps. Screen sharing may add ms to cut wm CPU.
- Very low RAM for whole DE: RAM growth is a cost in every report; no always-on reservation without budget.
- Perf work: profile first from owner captures (`~/.local/state/stilra/profiles`, `logs/wm.log`); trial names span ≥10%; profiler blind → profiler slice first. Stop rule: `perf-phase` skill.
- Order: roadmap stages. Finish current feature's parallel slices before next feature. Files low priority.
- After feature queue: high-level API phase (packages/ wiring → libs/ builders, then libs/ itself), no benches; then perf.

## Agents

- Code agents: `codex/gpt-6.2-sol`, `{thinkingOptionId: medium, modeId: full-access}` (Claude: `claude-sonnet-5-5` medium, bypassPermissions). Manager only: Opus or `gpt-6.2-astra` medium.
- Spawn batched: `create_workspace` (worktree off main) then `create_agent` with its workspaceId. One CPU pair each from 1,9 … 7,15; never 0,8.
- Paseo pinned off CPUs 0,8: at session start and after Paseo restart check `taskset -pc <paseo pid>`; re-pin app.slice procs with `taskset -a -c -p 1-7,9-15 <pid>`.
- One bug or feature per agent. New owner request = new agent (branch off running one if same files). Split work over 3+ modules or ~60 calls into parallel slices, spec contract first.
- Keep pipeline full: after each merge or spawn start every unblocked slice; path overlap → "second to merge rebases".
- Briefs: Work loop fields, exact files/symbols, settled owner questions, target `libs/` crate, perf targets for hot paths, journey steps, bench scope. Markdown-only → `just check-docs`. Visual → mockup first.
- `send_agent_prompt` with `notifyOnFinish: false`. Wait for notifications; never poll or send status-only messages. Rule change hitting in-flight work: one-line steer quoting the rule.
- Claude agents: read `contextWindowUsedTokens` on notification. Any agent >250k: interrupt "commit, report, stop"; re-cut remainder for a fresh agent.
- Keep agent until its branch merges; then batch `archive_workspace`, `git worktree prune`, `git branch -d`.

## Merge

- Lead alone merges. Pin `git branch -f <b>-a <SHA>`; `scripts/dev/lead-merge <b>-a [more-a]` with run_in_background (runs all journey cases), one gate at a time. Never commit on main during a gate.
- FAIL → `git reset --keep <last green>`, route failure to agent. Code conflict → agent rebases, or lead resolves + full `just check`. Docs-only conflict → `just check-docs`.
- Reject: feature/bug without failing-first journey step; perf claim without one-line generic rule in performance.md.
- Roadmap: lead alone applies agents' `roadmap:` lines once per merge wave and clears Now.
- Visual: owner approves mockup before build-out and again before merge. Lead Reads every crop at 2×, rejects resampled crops (size not an exact scale-1/2 or native capture, soft text, uneven outlines), measures padding inside compound controls itself, checks default theme colors; bounces silently. Judge taste, not only metrics: any doubt → bounce. Auto-reject crude UI: stacked outlined buttons as settings, "Label · Value" button text, heavy bold or fallback fonts, oversized accent blocks, loose unaligned text, popovers/menus whose edges miss the trigger or content grid lines, columns floating apart, single-option choices, controls whose look and behavior differ (down-chevron row opening a side flyout).

## State

Update per merge wave; current only.

- Running: portal-redesign `ddc19319` (whole-row mockups, owner approval before build), widgets-consolidate `0792196c`, drop-design-docs `6dea8f0f`, profiler slices off profile-audit `c72acf4c4` (prof-collector `d73f40a6` integrates stacks/frames/gpu/services).
- Stale Paseo workspaces from merged slices: batch-archive those with `main..branch` empty and clean trees.
- Next: owner post-push Paseo capture; WM perf from ranked owner capture (4 agents).
