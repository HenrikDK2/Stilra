@AGENTS.md

## Agent model selection

Choose the model per agent from the task, workers included. Pass the family alias, never a pinned ID or version; never leave it unset.

- `haiku`: automation and mechanical work: scripts, routine checks, formatting, renames, documentation and instruction edits.
- `sonnet`: everyday work: bug fixes (including finding their cause), small features, well-scoped changes.
- `opus`: only clearly hard work: cross-component redesigns, architecture, full audits, and bugs a `sonnet` attempt failed to fix.

Pick the lowest level that can do the task. When unsure, use `sonnet`.

## Session

- Roles, solo mode and agent rules: [shared agent rules](docs/agents/SHARED.md).
- Start every session from fresh `origin/dev`. Act as lead unless launched as a worker.
- Integration into `dev` follows [SHARED](docs/agents/SHARED.md): workers push their own clean increments; one integrator handles only stacked or conflicting ones. Never force-push `dev`. Pull requests remain `dev` to `main` only.
- At most 4 agents compile at once in this container; others wait or move to cloud sessions.
- Never run full suites (`just verdict`, `just gate`, `just gate --changed`, `just check`, `just full`); run only targeted local tests and checks. PR CI is where the full suite runs.
- Workers commit on their own worktree branch and push with `git push origin HEAD:<target>`. Never check out, reset or move the lead's branch from a worktree.
- Cloud containers may lack `just` or Nix. Install `just` with `cargo install just --locked`. If Nix is missing, report which targeted checks could not run instead of skipping them silently.
- Measure GPU work with the project's Mesa software renderer (lavapipe) through `just stress`. Report results as GPU work under lavapipe, never as physical GPU gains.
- Desktop (DE) scope for performance work is defined in [performance](docs/development/performance.md#desktop-scope).

## Cloud sessions

- Independent work packages run as separate cloud sessions: `create_session` with `source_url` of this repo, `source_revision: dev`, the family-alias `model` from the model rules, and the environment named "Stilra" (`list_environments`). Each has its own CPUs.
- Local subagents are for short reads, relays and work that depends on local worktrees.
- Cloud workers rebase on `origin/dev` and push `HEAD:dev` themselves.
- Briefs are self-contained: rules, task, delivery, and a report of at most 5 lines.
- Check progress with `get_session` or `list_events`; never poll.
