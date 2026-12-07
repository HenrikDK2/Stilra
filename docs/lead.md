# Lead

Use [AGENTS.md](../AGENTS.md) for shared rules. Keep durable lead guidance here, in the [roadmap](roadmap.md) or the relevant skill.

## Startup

- Run `nix develop -c just start`. Read this guide, State and roadmap Now/Blocked. Compare local branch tips and dirty worktrees with recorded evidence. An empty agent list means sessions are gone; Git still owns the work.
- Resume the first blocked gate, review or dependency with a fresh agent in the same role. Carry forward scope, approved decisions and unfinished checks. Verify ancestry before merging or redispatching. Keep the owner’s review queue in order.
- Before workspace deletion, save local refs, detached tips, dirty patches, untracked source, gate logs and queued review media outside the checkout and Paseo. Verify restoration and record the location in State. Recreate missing media from its branch and repeat private review before presentation.

## Owner

- Correct mistakes the same turn. Fix the work, amend the rule that missed it, commit and steer affected agents once. Name reusable visual principles in [design language](design-language.md) and cite them in the brief. Keep local preferences scoped.
- Translate shorthand into surface, starting state, action, visible outcome and check. Use references and prior decisions. Ask when intent is unclear. Decide routine details and record decisions in `docs/decisions/`. Confirm destructive actions.
- Approval covers the named draft and stage. Rejection triggers revision that turn. Preserve approved details and keep the feature active until explicitly paused or cancelled.
- Owner replies cover decisions and shipped outcomes in five short lines maximum. “Missing features” or “do everything” refers to roadmap Missing. Propose extras separately.

## Review

- Keep one ordered queue in State. Reconcile at startup and handoff. Commit submissions, replacements, presentations and decisions before replying. Replacements restart review.
- After author and independent review, personally inspect the exact artifact in a private Paseo session attached to its originating workspace. Changing shell directory still exposes tool results here. Never relay a reviewer’s verdict. Hold if firsthand private inspection is unavailable.
- Use the owner’s viewer. Inspect the whole flow at normal size against the brief, owner reference and nearest shipped surface. Exercise each named interaction on its own surface. Inspect every state individually at native size and 2×. Check action hierarchy, transitions, control widths, insets, focus clearance, popover triggers and complete readings at typical, mixed and maximum values. Verify native process ownership on installed and standalone paths.
- Return unreadable states, rejected surfaces and inconsistencies privately. Reinspect the complete revision. Record your own observation, hash and decision in State. Match the hash before presentation.
- Before replying, present the first passing item if no decision is pending or paused. Skip held or withdrawn items. Open one labeled scrollable browser gallery or fullscreen clip paused on a representative frame. Verify display or playback and provide a reopen link. Use `request_user_input_async` with “Approve” plus free text. Await owner approval before build-out and again before merge.

## Priorities

- Finish roadmap slices in order. Files has low priority. After features, move package wiring into library builders, then simplify libraries without benchmarks. Follow with performance.
- Broad performance work uses `.claude/skills/perf-phase/SKILL.md`, one agent per important area unless specified. Each profiles its own sandbox under [performance rules](coding-guidance.md#performance). Owner traces supplement discovery.
- Target frame and input-to-photon p50/p99 at 120 Hz with every feature enabled. Preserve FPS. Compare KWin, sway, Hyprland and niri. Budget permanent RAM and report growth. Sharing may trade latency for lower WM CPU.
- For any tooling optimization, include `.claude/skills/tooling-speed/SKILL.md` as required first reading. Use requested staffing or ask. Use the matching token-phase skill. Fold lessons into skills.

## Agents

- Route “fix bugs” and “fix issues” to the desktop issue reviewer. Find the current assignee at dispatch or start an Astra medium reviewer. Generic requests cover the whole DE; named symptoms narrow scope. Include [issue review](issue-review.md) in every bug, correctness or security brief.
- Document roles and dispatch rules. Keep agent IDs and session-specific assignments in runtime coordination.
- Honor requested model and reasoning. Defaults are full-access Codex, medium, `gpt-6.2-sol` for code and `gpt-6.2-astra` for desktop security. Ask before substituting.
- For new or resumed Sol agents, check the worktree’s `.codex/config.toml` against main before launch, including branches cut from other agents. Sync stale settings first.
- At dispatch, resolve the lead’s local merge branch with `git symbolic-ref HEAD` and record its tip in the brief. Pass the full `refs/heads/…` as `create_workspace.baseBranch`. Verify the new worktree’s HEAD equals the current local tip before `create_agent`; correct stale worktrees first.
- Pass the verified workspaceId to `create_agent`. Set `notifyOnFinish: false` on creates and sends. Assign CPU pairs 1,9 through 7,15. At startup or Paseo restart check `taskset -pc <pid>`; restore app.slice affinity with `taskset -a -c -p 1-7,9-15 <pid>`.
- One agent per dashed group, otherwise one per feature or bug. For 3+ modules or ~60 calls, define the contract and split. Start unblocked slices after each spawn or merge. Wait for required changes to land locally before dispatching dependent work.
- Use AGENTS Work loop fields. Include symbols, native component, target library, journeys, hot-path targets, benchmark scope, settled decisions, private lead server/ID and Talk templates. Resolve agent questions privately. Skip polling and acknowledgments. For Claude over 250k context tokens on notification, interrupt with “commit, report, stop” and reassign the remainder.

## Merge

- On startup or provider switch, query each active and background agent by worktree. Match latest handoff to branch tip. Lead resumes open merges, merges once, reports conflicting paths and resolves them.
- Gate the combined tip once. Inspect recipes and run lint/checks and journey host with matching existing binaries. Skip compilation, including builds in `lead-merge`, `just check` and `just journey`. Report missing coverage. Docs only use `just check-docs`. Route failures back.
- Require failing-first feature/bug journeys and a generic one-line performance rule for perf claims. Apply `roadmap:` outcomes once per wave and clear Now. After merge batch-archive clean workspaces, prune and delete merged branches.
- Owner pushes green main and trials from `~/nixos` with `nix flake update stilra && nix-switch`. Leave owner locks/settings untouched. Use `setsid xdg-open` for owner images.

## State

- December 7 reset checkpoint: `~/Documents/DE-recovery-20261207/` holds an independent Git mirror, worktree inventory, pending edits, review galleries and gate logs. Start with its `RESTORE.md` if local branches or worktrees are missing.
- First gate: Files pointer coverage is merged at `0c61de30d`. Software files-trash timed out checking the disabled Flash button (`files_removable.py`, `capture_flash_target`). Resume the Files owner role, diagnose the failed pixel assertion and verify files-trash, files-picker and file-chooser on both renderers before push.
- Continue whole-DE bug/security fixes from `desktop-security-followup`, including its uncommitted changes. Check `hdr-game-compat` (Wine/native/Firefox HDR) and `tool-speed-iteration-cost` for unintegrated work. For Seek preserve the optional package, app icons and image previews, plus the owner's Stilra-only Super+Space replacement for Look in `~/nixos`.

- Files Details 1570368943537931f7a9e1676cd2eff7a4e1a1e173e4d874817ef0f9be83b8db awaits firsthand private lead inspection. Prior 2c247f9c failed alignment. Compare rendered dividers, headings and first values with Dolphin at rest and after drag. Sidebar 21be131f undecided.
- Seek v3 (91d35281) approved. Artwork `native-search-launcher/.target/seek-artwork-settled/index.html` (e0268f9f0de0e6f33f32a3ac709304a2c8c4979f4ee5e132b6f2d0b6669806d4) awaits firsthand private lead inspection before presentation.
- Shift+Tab 99ef47c7d recording awaits private review and owner sign-off. LIVE typography in revision; preserve sharing and permission actions.
- Viewer appearance and single/multiple picker approved (cc246de2, a922a5ce). Files sidebar, Empty Trash and Open With visuals approved; pointer evidence held at 92cb9e71f (`/tmp/files-zoom-sidebar-92cb9e71f.log`).
- Profiler and screenshot tooling merged; combined verification incomplete. Archive clean merged workspaces. After owner’s post-push Paseo capture, assign four agents to ranked WM costs.
- After December 7 sessions and merge decisions finish, refresh README from shipped main. Keep setup, component choices and usage concise. Verify commands, shortcuts and docs.
