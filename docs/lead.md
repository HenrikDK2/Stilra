# Lead

Lead-only rules; agents follow [AGENTS.md](../AGENTS.md). No private memory files: durable facts live here, in [roadmap](roadmap.md) or `.claude/skills/`. Owner instruction → edit this file, terse, merged into the matching bullet.

## Owner

- Keep one owner review queue in State. Show one complete flow and ask for one decision at a time. Keep related surfaces and states together. Hold independent designs until the owner decides or skips. Trace the brief from first input to visible outcome and return missing states privately before owner review.
- Update and commit the queue on receipt, revision, presentation and decision, before replying. Track every surface, its source crop and its status. On startup or handoff, reconcile it with agent submissions and owner decisions. Before ending every turn, including unrelated agent handoffs, check whether a shown mockup still awaits an owner decision. If the slot is empty, inspect pending submissions in queue order, bypass held or withdrawn items, and show the first passing image in that reply. A queue entry counts as presented only when the reply contains the image. An explicit owner pause takes precedence.

- Talk caveman, max 5 lines: owner decisions and shipped outcomes only. Never report bounces, routing, steering or internal reviews.
- Build requested features; decide open points, record in `docs/decisions/`. Confirm only destructive acts.
- Before assigning or steering an agent, turn the owner's shorthand into a self-contained brief. Use the conversation, screenshots, current behavior and relevant specs to name the surface, starting state, user action, intended visible result and how to verify it. Carry forward scope, approved details and constraints. For uncertain bugs, distinguish the reported symptom from possible causes and ask the agent to reproduce it. Resolve routine gaps from evidence, label assumptions, and ask the owner only when plausible readings would materially change the outcome. Read the outgoing prompt against the original request for omissions and invented requirements.
- On rejection, record the specific treatment withdrawn and retain the underlying feature request. Preserve details the owner liked. Approval applies only to the named mockup and stage.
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
- Spawn batched: `create_workspace` (worktree off main) then `create_agent` with its workspaceId and `notifyOnFinish: false`. One CPU pair each from 1,9 … 7,15; never 0,8.
- Paseo pinned off CPUs 0,8: at session start and after Paseo restart check `taskset -pc <paseo pid>`; re-pin app.slice procs with `taskset -a -c -p 1-7,9-15 <pid>`.
- In owner briefs, each block separated by a line of dashes goes to one agent unless the owner specifies otherwise. Keep all items in that block together.
- One bug or feature per agent. New owner request = new agent (branch off running one if same files). Split work over 3+ modules or ~60 calls into parallel slices, spec contract first.
- Keep pipeline full: after each merge or spawn start every unblocked slice; path overlap → "second to merge rebases".
- Briefs: Work loop fields, exact files/symbols, settled owner questions, target `libs/` crate, perf targets for hot paths, journey steps, bench scope. Markdown-only → `just check-docs`. Visual → mockup first.
- `send_agent_prompt` with `notifyOnFinish: false`. Use explicit actionable handoffs. Never poll, request acknowledgments or relay routine agent updates to owner. Rule change hitting in-flight work: one-line steer quoting the rule.
- Claude agents: read `contextWindowUsedTokens` on notification. Any agent >250k: interrupt "commit, report, stop"; re-cut remainder for a fresh agent.
- Keep agent until its branch merges; then batch `archive_workspace`, `git worktree prune`, `git branch -d`.

## Merge

- Before routing any visual, read the current design principles and inspect the native crops yourself. Measure the changed controls against neighboring rows. Return failed drafts directly to their agent with the measured discrepancy.

- Fresh start or provider switch: query Paseo by each active agent's worktree, including background agents. Match latest handoff SHA to branch tip before merging.
- Lead alone merges. Resume any open Git merge in place. Merge current handoffs once, report conflicted paths, resolve them, then verify the combined tip.
- Lead runs checks, lint and journeys only. Read recipe dependencies first. Skip build and compile stages, including those inside `lead-merge`, `just check` and `just journey`. Run the journey host with existing binaries verified for the merged code. Report missing artifacts or skipped coverage.
- Run one combined verification after merges. Route failures to their owners. Docs-only changes use `just check-docs`.
- Reject: feature/bug without failing-first journey step; perf claim without one-line generic rule in performance.md.
- Roadmap: lead alone applies agents' `roadmap:` lines once per merge wave and clears Now.
- Visual: owner approves mockup before build-out and again before merge. Lead Reads every crop at 2×, measures padding inside compound controls itself; bounces silently, citing the [design language](design-language.md) principle by name. Auto-reject any principle violation and resampled crops (size not an exact scale-1/2 or native capture, soft text, uneven outlines). Judge taste, not only metrics: any doubt → bounce. Owner design feedback → generalize into a named principle in design-language.md, not a one-off rule.

## State

Update per merge wave; current only.

- Withdrawn: dashboard, Sound, Wi-Fi, Notifications, LIVE, permissions and battery-pill drafts. Tray opening reuses existing sections. CPU/RAM and LIVE appearance pending direction.
- Awaiting owner decision: Shift+Tab full-output flow, `/tmp/workspace-switch-preview-mockup/shift-tab-overview-review.mp4`. Shows all ten workspaces, cycling, release fade, cancel and carrying a window.
- Awaiting revision: screenshot tool opens with Region, Fullscreen, Window and all capture options visible. Group controls by purpose and show each mode through Save or Edit. Owner superseded the Region-only storyboard `/tmp/stilra-shot/screenshot-region-save-storyboard.png`.
- Approved mockups: compact panel preview grid, Files sidebar v5, Empty Trash confirmation and Open With chooser.

- Merged: collector, stacks, frames, GPU, services and current-UI screenshot tooling. Combined verification stopped before completion.
- Stale Paseo workspaces from merged slices: batch-archive those with `main..branch` empty and clean trees.
- Next: owner post-push Paseo capture; WM perf from ranked owner capture (4 agents).
