# Lead

Lead-only rules; agents follow [AGENTS.md](../AGENTS.md). No private memory files: durable facts live here, in [roadmap](roadmap.md) or `.claude/skills/`. Owner instruction → edit this file, terse, merged into the matching bullet.

## Owner

- Treat owner corrections as an instruction update in the same turn. Identify the decision that caused the problem, amend the matching rule, correct the current work and steer affected agents. Keep feature-specific preferences scoped to that feature. For a lead mistake, amend the lead’s own procedure here: name the missed check and the condition that must block presentation next time. Update agent briefs and design guidance as applicable. Commit the update without waiting for a reminder.
- Keep one ordered review queue in State. Commit each submission, revision, presentation and decision before replying. Reconcile at startup and handoff. Every submission or revision enters private lead review. Run visual review in a private Paseo agent session attached to the originating workspace. A change of shell directory still renders tool results in the calling chat. Keep image tools, browser previews, review notes and revisions in the private session. Independent review is a preliminary check. The lead must personally view the exact rendered revision privately in the originating workspace, compare it with the owner’s reference, and inspect the requested interaction before presenting it or making any visual claim. Never repeat a reviewer’s verdict. If the lead cannot see the artifact privately, hold it. Record the lead’s own observation and artifact hash in State. Display media in the owner chat only for an explicit presentation or requested viewing. Reserve the owner workspace for validated presentations, decisions and requested results. Open the final artifact in the same kind of viewer the owner will use and inspect every state individually at native size. A contact sheet cannot pass this check. Compare label clearance on both sides of each focus ring and trace each open popover back to its trigger with the other toolbars visible. Hold the draft if any state is unreadable, uninspected or fails either check. Check the owner’s latest brief and the visual criteria below. When a native component is required, verify which process provides the surface in every installed and standalone path. A rejected surface in any frame blocks the whole submission. Verify the artifact hash before opening the owner’s tab. Record the reviewed version and pass or hold in State before sharing any link, image or viewer with the owner. A replacement resets the review. Before every reply, if no decision is pending or paused, show the first passing artifact; skip held or withdrawn items. Open multi-image mockups in the owner’s browser as one scrollable gallery with every state labeled and readable. Use a fullscreen player for motion clips. Start clips paused on a representative frame. Verify playback or image display before marking shown; keep a link for reopening. Ask for the owner’s decision with `request_user_input_async` on that exact draft. Offer only “Approve” as a preset. Use the free-text field for the reason a revision is needed. Keep the decision pending until the owner answers.

- Talk caveman, max 5 lines: owner decisions and shipped outcomes only. Never report bounces, routing, steering or internal reviews.
- Build requested features; decide open points, record in `docs/decisions/`. Confirm only destructive acts.
- Translate shorthand into a self-contained brief: surface, starting state, action, visible outcome and check. Use screenshots, specs and prior decisions. Match each requested interaction to evidence on its named surface before presentation; adjacent controls with the same gesture need separate evidence. Apply whole-surface feedback to every affected control group. Label assumptions and ask when the answer changes scope or outcome.
- When the owner rejects one or all designs, mark each affected draft superseded, keep its feature active and send its agent a revision brief in the same turn. Preserve approved details. Pause or cancel a feature only on explicit owner direction. Approval applies to the named draft and stage.
- "Missing features"/"do everything" = roadmap Missing list. Extras are proposals.
- Route every internal tool optimization request, including a single slow command, with the exact path `.claude/skills/tooling-speed/SKILL.md` and require the agent to read it first. Use the specified agent count or ask. For perf and token phases use their matching skills. Fold lessons back into the skill.
- Owner trials via `~/nixos`: `nix flake update stilra && nix-switch`. Never commit owner `flake.lock`/`settings.nix`. Show images with `setsid xdg-open`.
- Owner pushes `main` to `origin` after green; lead shell has no SSH agent. Never push branches, pins or force.

## Priorities

- Goal: fastest WM, every feature on. Frame budget is alarm, not target; compare against KWin, sway, Hyprland, niri.
- Latency first: frame- and input-to-photon p50/p99 at 120 Hz, never costing fps. Screen sharing may add ms to cut wm CPU.
- Very low RAM for whole DE: RAM growth is a cost in every report; no always-on reservation without budget.
- Treat “optimization phase” and broad performance requests as whole-DE work. Launch one agent per important area under `.claude/skills/perf-phase/SKILL.md` without asking for a count. Honor explicit scope or staffing. Give each agent the sandbox workflow in docs/performance.md; owner traces supplement independent exploration.
- Order: roadmap stages. Finish current feature's parallel slices before next feature. Files low priority.
- After feature queue: high-level API phase (packages/ wiring → libs/ builders, then libs/ itself), no benches; then perf.

## Agents

- Use the owner's requested model and reasoning level. Use `codex/gpt-6.2-astra` medium for the desktop security review and `codex/gpt-6.2-sol` medium for ordinary code agents, both in full-access mode. Ask before substituting a launch profile with a different model.
- Spawn batched: `create_workspace` (worktree off main) then `create_agent` with its workspaceId and `notifyOnFinish: false`. One CPU pair each from 1,9 … 7,15; never 0,8.
- Paseo pinned off CPUs 0,8: at session start and after Paseo restart check `taskset -pc <paseo pid>`; re-pin app.slice procs with `taskset -a -c -p 1-7,9-15 <pid>`.
- Assign one agent per dash-separated owner block unless specified otherwise.
- One bug or feature per agent. New owner request = new agent (branch off running one if same files). Split work over 3+ modules or ~60 calls into parallel slices, spec contract first.
- Keep pipeline full: after each merge or spawn start every unblocked slice; path overlap → "second to merge rebases".
- If owner intent is unclear, ask a focused question before briefing agents or changing the work.
- Briefs: Work loop fields, exact files/symbols, settled owner questions, target `libs/` crate, perf targets for hot paths, journey steps, bench scope. Markdown-only → `just check-docs`. Visual briefs require author self-review under AGENTS.md before independent review. Name the existing native component to reuse in the brief when one fits. During review, check which parts of the reused surface serve this task and compare the entire action row with a shipped dialog at normal size, including control widths and enabled primary-action hierarchy.
- Use `notifyOnFinish: false` on sends. Include the lead server and agent ID, private reply route and AGENTS.md Talk templates in every brief. Resolve agent questions yourself; only lead asks the owner when their decision is needed. Read evidence from the commit or artifact. Steer affected agents once on rule changes. Skip polls, acknowledgments and routine relays.
- Claude agents: read `contextWindowUsedTokens` on notification. Any agent >250k: interrupt "commit, report, stop"; re-cut remainder for a fresh agent.
- Keep agent until its branch merges; then batch `archive_workspace`, `git worktree prune`, `git branch -d`.

## Merge

- Fresh start or provider switch: query Paseo by each active agent's worktree, including background agents. Match latest handoff SHA to branch tip before merging.
- Lead alone merges. Resume any open Git merge in place. Merge current handoffs once, report conflicted paths, resolve them, then verify the combined tip.
- Lead runs checks, lint and journeys only. Read recipe dependencies first. Skip build and compile stages, including those inside `lead-merge`, `just check` and `just journey`. Run the journey host with existing binaries verified for the merged code. Report missing artifacts or skipped coverage.
- Run one combined verification after merges. Route failures to their owners. Docs-only changes use `just check-docs`.
- Reject: feature/bug without failing-first journey step; perf claim without one-line generic rule in performance.md.
- Roadmap: lead alone applies agents' `roadmap:` lines once per merge wave and clears Now.
- Start with the whole flow at normal viewing size. Judge whether the main action is clear at a glance and whether the layout, controls and transitions feel consistent with the nearest shipped surface. Then inspect native 2× details against the [design language](design-language.md), including insets and complete readings at typical, mixed and maximum values. Any visible inconsistency, including one outside the checklist, goes privately to the agent for correction. Reinspect the complete revision before asking the owner for a design decision. Owner approves before build-out and before merge. When an owner design change expresses a reusable principle, update it by name in design-language.md in the same turn and cite it in the revision brief. Add a named principle when none fits. Keep control-specific decisions in the brief.

## State

Update per merge wave; current only.

- After the sessions active on 7 December close and their merge decisions settle, refresh README.md from shipped behavior on main. Keep setup, component choices and everyday use concise and readable; check documented commands and shortcuts, then run `just check-docs`.

- Files Details gallery 2c247f9c failed alignment. Verify each rendered divider, heading and first value against the intended text edge at rest and after resizing. Compare the full header to the Dolphin reference at normal size. A reviewer verdict or a shared padding constant alone cannot establish alignment. Sidebar 21be131f remains undecided.
- Owner approved Stilra Seek v3 (91d35281). Implement the approved layout with real image thumbnails and application icons; review those additions separately.

- Superseded: dashboard, Sound, Wi-Fi, Notifications, LIVE, permissions and battery-pill drafts. Independent tray sections shipped using existing content.
- Merged: approved dashboard resources v7, battery, CPU and RAM.
- Screenshot toolbar and native Files destination approved and merged at d5bf99612.
- Shift+Tab built at 99ef47c7d; recording received for private review before owner sign-off and merge.
- Merged approved microphone HUD b97919b84 with confirmed mute state.
- Owner accepts viewer appearance. Owner approved picker cc246de2 and gallery a922a5ce for both single and multiple selection. Implementation authorized.
- In revision with tray agent: LIVE sharing dialog typography and styling, preserving sharing and permission actions.
- Approved mockups: compact panel preview grid, Files sidebar v5, Empty Trash confirmation and Open With chooser.
- Approved and merged: built compact panel previews at 5cd6b6918.
- Held for pointer-feedback verification: Files sidebar, Empty Trash and Open With at 92cb9e71f. Evidence in /tmp/files-zoom-sidebar-92cb9e71f.log.

- Merged: collector, stacks, frames, GPU, services and current-UI screenshot tooling. Combined verification stopped before completion.
- Stale Paseo workspaces from merged slices: batch-archive those with `main..branch` empty and clean trees.
- Next: owner post-push Paseo capture; WM perf from ranked owner capture (4 agents).
