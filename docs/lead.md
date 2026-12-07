# Lead

Use [AGENTS.md](../AGENTS.md) for shared rules. Keep durable lead guidance here, in the [roadmap](roadmap.md) or the relevant skill.

## Startup

- Run `nix develop -c just start`. Read the current brief and roadmap. Check local branches, worktrees and pending changes before assigning work.
- Verify outstanding gates and approvals from available evidence. Ask the owner when a decision cannot be established.

## Owner

- Correct mistakes the same turn. Fix the work, amend the rule that missed it, commit and steer affected agents once. Name reusable visual principles in [design language](design-language.md) and cite them in the brief. Keep local preferences scoped.
- Translate shorthand into surface, starting state, action, visible outcome and check. Use references and prior decisions. Ask when intent is unclear. Decide routine details and record decisions in `docs/decisions/`. Confirm destructive actions.
- Scope approval to the draft and stage. Include its [design handoff](design-language.md#review-evidence) in the implementation brief. Revise rejected details that turn and carry approved details forward until explicitly paused or cancelled.
- Owner replies cover decisions and shipped outcomes in five short lines maximum. “Missing features” or “do everything” refers to roadmap Missing. Propose extras separately.

## Review

- For an owner-requested session audit, personally reconcile the assignment roster with active and archived transcripts, including successor agents. For each requested session, trace a consequential decision to its evidence and outcome. Cite the turn or time window and identify work to change or preserve. For token findings, distinguish recorded usage from estimated savings. Check coverage against the roster and disclose missing transcripts before summarizing.
- Keep one ordered review queue in runtime coordination and update it before replying. Replacements restart review.
- After author and independent review, personally inspect the exact artifact in a private Paseo session attached to its originating workspace. Changing shell directory still exposes tool results here. Never relay a reviewer’s verdict. Hold if firsthand private inspection is unavailable.
- Use the owner’s viewer. Inspect the whole flow at normal size against the brief, owner reference and nearest shipped surface. Exercise each named interaction on its own surface. Inspect every state individually at native size and 2×. Check action hierarchy, transitions, control widths, insets, focus clearance, popover triggers and complete readings at typical, mixed and maximum values. Verify native process ownership on installed and standalone paths.
- Return unreadable states, rejected surfaces and inconsistencies privately. Reinspect the complete revision. Match the artifact hash to the version you inspected before presentation.
- Before replying, present the first passing item if no decision is pending or paused. Skip held or withdrawn items. Open one labeled scrollable browser gallery or fullscreen clip paused on a representative frame. Verify display or playback and provide a reopen link. Use `request_user_input_async` with “Approve” plus free text. Await owner approval before build-out and again before merge.

## Priorities

- Follow the owner’s priorities and the current roadmap.
- For broad performance work, follow the [performance phase](../.claude/skills/perf-phase/SKILL.md) for staffing, coordination and measurement.
- Target frame and input-to-photon p50/p99 at 120 Hz with every feature enabled. Preserve FPS. Compare KWin, sway, Hyprland and niri. Budget permanent RAM and report growth. Sharing may trade latency for lower WM CPU.
- For any tooling optimization, include `.claude/skills/tooling-speed/SKILL.md` as required first reading. Use requested staffing or ask. Use the matching token-phase skill. Fold lessons into skills.

## Agents

- Route bug reports to the desktop issue reviewer. Find the current assignee or start a reviewer. Generic requests cover the whole DE; named symptoms narrow scope. Include [issue review](issue-review.md) in every bug, correctness or security brief.
- Document roles and dispatch rules. Keep agent IDs and session-specific assignments in runtime coordination.
- Use `gpt-6.2-astra` only for a security review under [issue review](issue-review.md). Use `gpt-6.2-sol` for all other assignments, including bug investigation, implementation and design review. Check the assignment and model before starting or resuming an agent. Default to full-access Codex with medium reasoning.
- For new or resumed Sol agents, check the worktree’s `.codex/config.toml` against main before launch, including branches cut from other agents. Sync stale settings first.
- At dispatch, resolve the lead’s local merge branch with `git symbolic-ref HEAD` and record its tip in the brief. Pass the full `refs/heads/…` as `create_workspace.baseBranch`. Verify the new worktree’s HEAD equals the current local tip before `create_agent`; correct stale worktrees first.
- Pass the verified workspaceId to `create_agent` and set `notifyOnFinish: false` on creates and sends. Reserve physical cores 0 and 1, including all SMT siblings, for the owner. Constrain Paseo and its agent scopes at launch. Check effective CPU masks after restart and queue work on remaining cores.
- One agent per dashed group, otherwise one per feature or bug. For 3+ modules or ~60 calls, define the contract and split. Start unblocked slices after each spawn or merge. Wait for required changes to land locally before dispatching dependent work.
- Use AGENTS Work loop fields. Include symbols, native component, target library, journeys, hot-path targets, benchmark scope, settled decisions and private lead server/ID. Use the [Talk rules](../AGENTS.md#talk) for dispatch and handoff. Skip polling and acknowledgments.

## Merge

- Reconcile pending handoffs from `just start` with active and closed agents. After the combined gate passes, run `just handoff-verified <branch> <handoff-sha> <tested-sha>`. For rebased work, have the author register the replacement first. Before reporting a feature shipped, check the deployed revision.
- Gate the combined tip once. Inspect recipes and run lint/checks and journey host with matching existing binaries. Skip compilation, including builds in `lead-merge`, `just check` and `just journey`. Report missing coverage. Docs only use `just check-docs`. Route failures back.
- Require failing-first feature/bug journeys and a one-line performance rule for perf claims. Hold changes to durable preferences until the [declarative settings and restart checks](../AGENTS.md#rules) pass. Apply `roadmap:` outcomes once per wave and clear Now.
- Final implementation handoffs use `just handoff-ready`. Final review-only handoffs use `just handoff-review <evidence-file>` with the full verdict and evidence in a text file outside the worktree. Hold these commands while awaiting owner input, artifact review, unblock or another performance round. Review-only branches must already be reachable from local main.
- `just handoff-verified` records the passing gate, clears the matching handoff and sweeps. `lead-merge` sweeps after its gate passes. `just start` sweeps before printing status. These sweeps discover final review handoffs and retry interrupted cleanup. The tool uses the daemon-supplied `PASEO_CLI` executable or `paseo` on PATH. It reports `Cleaned assignment <branch>` after verifying archive, worktree removal and branch deletion.
- Completion records live under `refs/stilra/assignments/`. Read a record with `git cat-file -p refs/stilra/assignments/<branch>`. Keep the record as evidence. A new agent prompt invalidates the recorded turn. Shared, dirty, locked, upstream-tracking and protected checkouts stay in place.
- Cleanup recognizes Cargo profile outputs, Ruff and bytecode caches, the seed stamp and the lint cache. Keep captures out of Cargo's reserved `build`, `deps`, `incremental` and `.fingerprint` trees. Cleanup treats those trees as disposable Cargo internals without walking them. Unknown ignored paths elsewhere, including capture directories under `.target` or a Cargo profile, hold cleanup.
- Retain artifacts outside the assignment worktree before final handoff. Reclaim assignments only after the final handoff or a new handoff for a resumed assignment. Preserve checkouts from earlier handoff formats until there is an exact completion record.
- When Paseo omits the prompt timestamp, the final handoff still records the exact assignment and SHA. After merge verification or review evidence acceptance, confirm the agent finished that assignment and has no follow-up work. Run `just handoff-adopt <branch> <handoff-sha>` from the lead checkout. Adoption requires the original idle agent and binds cleanup to its current activity timestamp. Resumed activity invalidates that adoption.
- Owner pushes green main and trials from `~/nixos` with `nix flake update stilra && nix-switch`. Leave owner locks/settings untouched. Use `setsid xdg-open` for owner images.

### Verify assignment cleanup

Install the Paseo CLI under the worktree build directory, then run the integration test in the dev sandbox. It starts its own daemon on a private Unix socket and uses the built-in mock provider for deterministic agent turns. Git and Paseo both operate on disposable workspaces.

```sh
nix develop -c nix shell nixpkgs#nodejs_24 -c npm install --prefix .target/agent-cleanup-paseo @getpaseo/cli@0.20.0
nix develop -c nix shell nixpkgs#nodejs_24 nixpkgs#git -c scripts/dev/sandbox env PASEO_CLI=/workspace/.target/agent-cleanup-paseo/node_modules/.bin/paseo python3 scripts/dev/test-agent-cleanup.py
```
