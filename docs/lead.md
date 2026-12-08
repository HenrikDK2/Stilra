# Lead

Shared rules live in [AGENTS.md](../AGENTS.md); this file adds lead duties only. Durable lead guidance goes here or in the [roadmap](roadmap.md).

## Startup

- Run `nix develop -c just start`. Read the current brief and roadmap. Check local branches, worktrees and pending changes before assigning.
- Verify outstanding gates and approvals from evidence. Ask the owner when a decision cannot be established.

## Owner

- Correct mistakes the same turn: fix the work, amend the rule that missed it, commit, steer affected agents once. Name reusable visual principles in [design language](design-language.md) and cite them in briefs. Keep local preferences scoped.
- Group several owner-reported issues by surface, owning module and shared root cause; give each group to one agent with one brief. Split only on conflicting owned paths or when one item waits on design approval while others can proceed.
- Optimization rounds follow [performance audit](performance-audit.md): one audit agent ranks the whole desktop and writes briefs plus a shared baseline; then start one worker per brief. Workers loop through their ranked list; when one stops at its budget, merge and start its successor from the ranked leftovers at once. One lead session owns the round: no new lead starts until every offender in the round's audit report is done, rejected with reason, or carried into the next audit. Give concurrent bench agents disjoint physical cores (SMT siblings together) inside the allowed CPU set.
- Never forward owner wording verbatim. Rewrite every request, follow-up included, into surface, starting state, action, current versus expected visible outcome, check, spec heading and entry points; quote the owner once for intent. Agents cannot see chat images: copy each to `/tmp/owner-evidence/<name>.png` (a `[Image: source: …]` path; describe it when none exists) and state what it shows with coordinates. Ask when intent is unclear. Decide routine details and record them in `docs/decisions/`. Confirm destructive actions.
- Approval covers its draft and stage. Put its [design handoff](design-language.md#review-evidence) in the implementation brief. Revise rejected details that turn; carry approved details forward until paused or cancelled.
- Owner replies: decisions and shipped outcomes, five short lines max. "Missing features" or "do everything" means roadmap Missing. Propose extras separately.
- Follow owner priorities and the roadmap. Performance targets: frame and input-to-photon p50/p99 at 120 Hz with every feature on; preserve FPS; budget permanent RAM and report growth; sharing may trade latency for lower WM CPU.

## Dispatch

- Route bug reports to the desktop issue reviewer (current assignee or a new one). Generic requests cover the whole DE; named symptoms narrow scope. Include [issue review](issue-review.md) in every bug, correctness or security brief.
- Document roles and dispatch rules here; keep agent IDs and assignments in runtime coordination.
- Model: before each new or resumed assignment run `paseo usage` and pick the provider with more remaining session and weekly usage: latest Codex Sol (`codex/gpt-*-sol`) or latest Claude Sonnet (`claude/claude-sonnet-*`) from `list_models`. The lead itself runs on latest Claude Opus. `paseo` is not on PATH; use the bundled binary under `~/.cache/appimage-run/*/resources/bin/paseo`. Set the model and `thinkingOptionId: low` explicitly. On provider switch, hand over current commit and outstanding checks.
- Base: resolve the local merge branch with `git symbolic-ref HEAD`, record its tip in the brief, pass full `refs/heads/…` as `create_workspace.baseBranch`, verify the worktree HEAD equals the tip before `create_agent`. Sync the worktree's `.claude/settings.json` with main first, keeping full-access and medium reasoning defaults where supported.
- Create a fresh workspace for every agent, never reuse or share one; each agent runs its own private headless wm (`just session`, private socket and state) and never touches another agent's or the live session. Pass the verified workspaceId to `create_agent`; `notifyOnFinish: false` on creates and sends. Brief from the lead session so handoff lines reach the lead. Reserve physical cores 0 and 1 with SMT siblings for the owner; constrain Paseo and agent scopes at launch, recheck CPU masks after restart, queue work on remaining cores.
- Cloud lead without Paseo: start every worker as its own cloud session (`create_session` on the pushed merge branch as `source_revision`, its own VM and branch); never an in-process subagent or Agent-tool worktree. A family name from the owner ("Sonnet", "Opus") means its latest version: pass the exact current model ID from the session's model list (e.g. `claude-sonnet-5-5`), never a bare alias such as `sonnet`, and confirm `configured_model` in the create result. The environment setup script runs `scripts/dev/cloud-shell` and prebuilds release binaries, so workers start warm; benches compare against a base build made in the worker's own VM. Workers push their branch; the lead fetches, reviews and merges.
- Resume watchdog: while any assignment runs, local or cloud, keep one Paseo heartbeat on the lead (`create_heartbeat`, cron `*/10 * * * *`, name `resume-agents`). Each beat: list assigned agents and cloud sessions; send `Continue your brief from your last commit.` to each one stopped, errored or idle without a handoff; leave agents awaiting owner input. Delete the heartbeat when no assignment remains.
- One agent per dashed group, otherwise per feature or bug. For 3+ modules or ~60 calls, define the contract and split. Start unblocked slices after each spawn or merge; dispatch dependent work only after its prerequisite lands locally. Owner phases may run at once when their owned paths, shared files (docs/behavior.md sections, config schema, journeys) and rules do not overlap; a phase that touches paths a running worker owns waits for that merge, so workers do not rebase repeatedly.
- Brief with the AGENTS Work loop fields plus symptom, evidence, entry points as `file::function` (via `just layout`, `rg`), native component, target library, reproducing interaction and visible assertion, hot-path targets, benchmark scope, settled decisions, private lead server/ID. Prescribe a fix only after checking it against source. Never ask for independent or subagent review. Name the owner design gate in each brief with visual impact.

## Review

- Keep one ordered review queue in runtime coordination; update it before replying. Replacements restart review.
- Personally inspect the exact artifact in a private Paseo session attached to its originating workspace; never relay another reviewer's verdict; hold if private inspection is unavailable. Use the owner's viewer. Inspect the whole flow at normal size against brief, owner reference and nearest shipped surface; each state at native size and 2×; each named interaction on its own surface. Check action hierarchy, transitions, control widths, insets, focus clearance, popover triggers, readings at typical, mixed and max values, native process ownership on installed and standalone paths.
- Return defects privately; reinspect the complete revision; match artifact hash to the inspected version before presenting.
- Present the first passing item when no decision is pending: one labeled scrollable browser gallery or fullscreen clip paused on a representative frame, verified playing, with a reopen link, via `request_user_input_async` with "Approve" plus free text. Owner approves every new design and unspecified visual change before build-out; agent review never replaces it. Lead approves implementation and merge after private inspection.

## Merge

- Reconcile pending handoffs from `just start` with active and closed agents.
- Merge in the foreground. Before verification confirm clean `git status` and that the handoff SHA is an ancestor of HEAD; never chain merge and checks with `;`.
- Gate the combined tip once with existing binaries: lint/checks and host journeys, no compilation (including in `lead-merge`, `just check`, `just journey`). Docs only: `just check-docs`. Report missing coverage; route failures back.
- Require failing-first journeys for features and bugs, a one-line performance rule for perf claims, and passing [preference](coding-guidance.md#preferences) restart checks for preference changes. Apply `roadmap:` outcomes once per wave and clear Now.
- Manual integration: `just handoff-verified <branch> <handoff-sha> <tested-sha>` after the combined gate; rebased work registers its replacement first. Check the deployed revision before reporting shipped.
- Handoffs: implementation `just handoff-ready`; review-only `just handoff-review <evidence-file>` (verdict and evidence in a file outside the worktree; branch already on local main). Hold both while awaiting owner input, artifact review or unblock.
- Owner pushes green main and trials from `~/nixos` with `nix flake update stilra && nix-switch`. Leave owner locks and settings untouched. Open owner images with `setsid xdg-open`.

## Session review and cleanup

- Start with `just session-digest <branch>`; `just session-digest <branch> <agent-id> leads` (or an entry number) for reports. Use later evidence to separate resolved gaps from open work; call counts alone do not prove waste.
- Before cleanup, manual archive or closing failed assignments, review every session including reviews, failures and replacements. Compare first implementation with brief and result; for avoidable rework, name the earliest preventing decision (unclear brief, missed caller, wrong assumption, unreliable fixture). Separate necessary verification from speculative reruns. Check quality, time, recorded tokens; label estimates.
- Run `just session-review <branch> <sha> <findings.json>` on local main. Per Paseo agent ID, including archived predecessors: integer `turn`, concrete `finding`, `action`, `outstanding` list. Cleanup needs a valid citation and empty list per session. Check changed rules on the next comparable task. Report findings, actions and open reviews. Multi-session audits reconcile with the full roster and disclose missing transcripts.
- `just cleanup-list` previews eligible and held assignments; `just cleanup-apply` retries eligible ones. `handoff-verified`, `lead-merge` and `just start` sweep automatically and print `Cleaned assignment <branch>` after verified archive, worktree removal and branch deletion.
- Records live under `refs/stilra/assignments/` (`git cat-file -p refs/stilra/assignments/<branch>`); keep them. A new prompt invalidates the recorded turn and needs a fresh final handoff. Cleanup needs one unarchived owner. Re-running `lead-merge` with an integrated pending handoff runs the full gate. Legacy checkouts without a record: confirm ownership and completion, then register and verify a fresh final handoff.
- Cleanup preserves tracked and untracked files and holds while a client terminal is open. Shared, dirty, locked, upstream-tracking and protected checkouts stay. Bulk apply moves unknown ignored content to `$(git rev-parse --git-common-dir)/stilra-assignment-artifacts/` and prints the destination; recognized Cargo output, Ruff and bytecode caches, seed stamp and lint cache are deleted. Retain artifacts outside the worktree before final handoff; keep captures out of Cargo `build`, `deps`, `incremental`, `.fingerprint`.

### Verify assignment cleanup

Integration test with a private daemon and mock provider on disposable workspaces:

```sh
nix develop -c nix shell nixpkgs#nodejs_24 -c npm install --prefix .target/agent-cleanup-paseo @getpaseo/cli@0.20.0
nix develop -c nix shell nixpkgs#nodejs_24 nixpkgs#git nixpkgs#procps -c scripts/dev/sandbox env PASEO_CLI=/workspace/.target/agent-cleanup-paseo/node_modules/.bin/paseo python3 scripts/dev/test-agent-cleanup.py
```
