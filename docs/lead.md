# Lead

Use [AGENTS.md](../AGENTS.md) for shared rules. Keep durable lead guidance here, in the [roadmap](roadmap.md) or the relevant skill.

## Startup

- Run `nix develop -c just start`. Read the current brief and roadmap. Check local branches, worktrees and pending changes before assigning work.
- Verify outstanding gates and approvals from available evidence. Ask the owner when a decision cannot be established.

## Owner

- Correct mistakes the same turn. Fix the work, amend the rule that missed it, commit and steer affected agents once. Name reusable visual principles in [design language](design-language.md) and cite them in the brief. Keep local preferences scoped.
- When the owner reports several issues, group them by surface, owning module and shared root cause, and give each group to one agent with a single brief. Split only when owned paths conflict or an item waits on owner design approval while others can proceed.
- Translate shorthand into surface, starting state, action, visible outcome and check. Use references and prior decisions. Ask when intent is unclear. Decide routine details and record decisions in `docs/decisions/`. Confirm destructive actions.
- Scope approval to the draft and stage. Include its [design handoff](design-language.md#review-evidence) in the implementation brief. Revise rejected details that turn and carry approved details forward until explicitly paused or cancelled.
- Owner replies cover decisions and shipped outcomes in five short lines maximum. “Missing features” or “do everything” refers to roadmap Missing. Propose extras separately.

## Review

Start with `just session-digest <branch>`. Read the indexed handoffs, tool failures and historical coverage gaps. Use `just session-digest <branch> <agent-id> leads` for all matching reports, or replace `leads` with an entry number to inspect it. Check later evidence to distinguish resolved gaps from open work. Tool-call counts alone cannot establish waste.

- Before workspace cleanup, review every agent session, including reviews, failures and replacements. Compare the first implementation with the brief and final result. For avoidable rework, identify the earliest decision where available evidence could have prevented it: an unclear brief, a missed caller, a wrong implementation assumption or an unreliable test fixture. Distinguish necessary verification from speculative reruns. Check output quality, time and recorded token use; label estimates.
- Run `just session-review <branch> <sha> <findings.json>` on local main. For each Paseo agent ID, including archived predecessors, give an integer `turn`, a concrete `finding`, an `action` and an `outstanding` list of remaining work or reviews. Cleanup requires a valid citation and an empty list for each session. Update the record after verifying resolution. Check changed rules on the next comparable task. Report findings, actions and open reviews at completion. Apply the same review before manual archive or closing failed assignments.
- For a requested multi-session audit, reconcile these findings with the full roster, including archived and successor agents. Disclose missing transcripts.
- Keep one ordered review queue in runtime coordination and update it before replying. Replacements restart review.
- Briefs never ask for independent or subagent review; the author reviews with `just review` and the lead reviews the handoff. After author review, personally inspect the exact artifact in a private Paseo session attached to its originating workspace. Changing shell directory still exposes tool results here. Never relay a reviewer’s verdict. Hold if firsthand private inspection is unavailable.
- Use the owner’s viewer. Inspect the whole flow at normal size against the brief, owner reference and nearest shipped surface. Exercise each named interaction on its own surface. Inspect every state individually at native size and 2×. Check action hierarchy, transitions, control widths, insets, focus clearance, popover triggers and complete readings at typical, mixed and maximum values. Verify native process ownership on installed and standalone paths.
- Return unreadable states, rejected surfaces and inconsistencies privately. Reinspect the complete revision. Match the artifact hash to the version you inspected before presentation.
- Before replying, present the first passing item if no decision is pending or paused. Skip held or withdrawn items. Open one labeled scrollable browser gallery or fullscreen clip paused on a representative frame. Verify display or playback and provide a reopen link. Use `request_user_input_async` with “Approve” plus free text. Await owner approval of the design before build-out. This covers every new design and any visual change the owner has not specified; name the gate in each brief with visual impact. Agent review never replaces it. The lead approves implementation and merge after private inspection.

## Priorities

- Follow the owner’s priorities and the current roadmap.
- For broad performance work, follow the [performance phase](../.claude/skills/perf-phase/SKILL.md) for staffing, coordination and measurement.
- Target frame and input-to-photon p50/p99 at 120 Hz with every feature enabled. Preserve FPS. Compare KWin, sway, Hyprland and niri. Budget permanent RAM and report growth. Sharing may trade latency for lower WM CPU.
- For any tooling optimization, include `.claude/skills/tooling-speed/SKILL.md` as required first reading. Use requested staffing or ask. Use the matching token-phase skill. Fold lessons into skills.

## Agents

- Route bug reports to the desktop issue reviewer. Find the current assignee or start a reviewer. Generic requests cover the whole DE; named symptoms narrow scope. Include [issue review](issue-review.md) in every bug, correctness or security brief.
- Document roles and dispatch rules. Keep agent IDs and session-specific assignments in runtime coordination.
- Before each new or resumed assignment, run `paseo usage` and pick the provider with more remaining session and weekly usage: the latest Codex Astra model (`codex/gpt-*-astra`) or the latest Claude Opus model (`claude/claude-opus-*`), as listed by Paseo `list_models`. Select the model and `thinkingOptionId: low` explicitly. When continuing work from another provider, hand over the current commit and outstanding checks.
- Before launch, sync the worktree’s `.claude/settings.json` with main, including on branches cut from other agents. Retain the full-access and medium reasoning defaults where supported.
- Merge in the foreground. Before verification, confirm a clean `git status` and that the handoff SHA is an ancestor of HEAD; never chain a merge and its checks with `;`.
- At dispatch, resolve the lead’s local merge branch with `git symbolic-ref HEAD` and record its tip in the brief. Pass the full `refs/heads/…` as `create_workspace.baseBranch`. Verify the new worktree’s HEAD equals the current local tip before `create_agent`; correct stale worktrees first.
- Brief with the symptom, evidence, owned paths, the observable result to reach and entry points as `file::function`, found with `just layout` and `rg`. Prescribe a fix or probe design only after checking it against source; otherwise ask the agent to find it.
- Pass the verified workspaceId to `create_agent` and set `notifyOnFinish: false` on creates and sends. Reserve physical cores 0 and 1, including all SMT siblings, for the owner. Constrain Paseo and its agent scopes at launch. Check effective CPU masks after restart and queue work on remaining cores.
- One agent per dashed group, otherwise one per feature or bug. For 3+ modules or ~60 calls, define the contract and split. Start unblocked slices after each spawn or merge. Wait for required changes to land locally before dispatching dependent work.
- Use AGENTS Work loop fields. Include symbols, native component, target library, exact reproducing interaction and visible assertion, hot-path targets, benchmark scope, settled decisions and private lead server/ID. Use Paseo messaging for cross-workspace agent IDs and follow the [Talk rules](../AGENTS.md#talk).

## Merge

- Reconcile pending handoffs from `just start` with active and closed agents. For manual integration, run `just handoff-verified <branch> <handoff-sha> <tested-sha>` after the combined gate passes. For rebased work, have the author register the replacement first. Before reporting a feature shipped, check the deployed revision.
- Gate the combined tip once. Inspect recipes and run lint/checks and journey host with matching existing binaries. Skip compilation, including builds in `lead-merge`, `just check` and `just journey`. Report missing coverage. Docs only use `just check-docs`. Route failures back.
- Require failing-first feature/bug journeys and a one-line performance rule for perf claims. Hold changes to durable preferences until the [declarative settings and restart checks](../AGENTS.md#rules) pass. Apply `roadmap:` outcomes once per wave and clear Now.
- Final implementation handoffs use `just handoff-ready`. Final review-only handoffs use `just handoff-review <evidence-file>` with the full verdict and evidence in a text file outside the worktree. Hold these commands while awaiting owner input, artifact review, unblock or another performance round. Review-only branches must already be reachable from local main. Both commands queue their line to the agent's Paseo parent; brief agents from the lead session so that parent is the lead.
- `just handoff-verified` records the passing gate, clears the matching handoff and sweeps. On local main, `lead-merge` does the same for the batch's unchanged handoff refs whose exact commits reached the tested tip. `just start` sweeps before printing status. These sweeps discover final review handoffs and retry interrupted cleanup. The tool uses the daemon-supplied `PASEO_CLI` executable or `paseo` on PATH. It reports `Cleaned assignment <branch>` after verifying archive in the client, worktree removal and branch deletion.
- Re-running `lead-merge` with an already integrated pending handoff runs the full gate because the current merge diff omits that handoff's changes.
- Completion records live under `refs/stilra/assignments/`. Read a record with `git cat-file -p refs/stilra/assignments/<branch>`. Keep the record as evidence. A new agent prompt invalidates the recorded turn. Shared, dirty, locked, upstream-tracking and protected checkouts stay in place.
- Cleanup requires one unarchived owner before archive and verifies that recorded owner's archived identity afterward. Archived predecessors stay in client history.
- Run `just cleanup-list` from the lead checkout to preview eligible and held assignments. A running agent can become eligible after it settles. A follow-up prompt requires a fresh final handoff. For legacy checkouts with no matching record, confirm ownership and completion, then have the assignment register a fresh final handoff and verify it on main. A final review handoff can register retained review evidence when the exact tip is already on main.
- Run `just cleanup-apply` from the lead checkout to retry all currently eligible assignments. Each run selects candidates once and rechecks them before archive. An open client terminal holds cleanup until it is closed. Sweeps and bulk apply both preserve tracked changes and untracked files.
- Ordinary sweeps leave unknown ignored artifacts in place. Bulk apply retains each ignored path containing unknown content, with its relative path intact, under a unique directory in `$(git rev-parse --git-common-dir)/stilra-assignment-artifacts/`. Inside `.target`, only the unknown entries (such as a capture directory or one inside a Cargo profile) are retained, without copying. Recognized Cargo output stays and is removed with the worktree, so retained storage does not grow by whole build trees. The tool prints the destination before moving files. Paths that cannot be renamed on the same device require manual relocation. Already moved files stay at the printed destination if cleanup is interrupted.
- Retain artifacts outside the worktree before final handoff. Cleanup recognizes Cargo profile outputs, empty Cargo scratch directories, Ruff and bytecode caches, the seed stamp and the lint cache. Keep captures out of Cargo's reserved `build`, `deps`, `incremental` and `.fingerprint` trees, which cleanup treats as disposable Cargo internals.
- When Paseo omits the prompt timestamp, a final handoff from an idle agent records its activity timestamp. Otherwise the session review supplies it: `just session-review` stores the idle activity the lead read, and further activity invalidates both.
- Owner pushes green main and trials from `~/nixos` with `nix flake update stilra && nix-switch`. Leave owner locks/settings untouched. Use `setsid xdg-open` for owner images.

### Verify assignment cleanup

Install the Paseo CLI under the worktree build directory, then run the integration test in the dev sandbox. It starts its own daemon on a private Unix socket and uses the built-in mock provider for deterministic agent turns. Git and Paseo both operate on disposable workspaces.

```sh
nix develop -c nix shell nixpkgs#nodejs_24 -c npm install --prefix .target/agent-cleanup-paseo @getpaseo/cli@0.20.0
nix develop -c nix shell nixpkgs#nodejs_24 nixpkgs#git nixpkgs#procps -c scripts/dev/sandbox env PASEO_CLI=/workspace/.target/agent-cleanup-paseo/node_modules/.bin/paseo python3 scripts/dev/test-agent-cleanup.py
```
