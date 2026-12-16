@AGENTS.md

## Agent model selection

When launching agents, workers included, choose the model automatically from the task. Always pass the family alias so the latest version is used; never pin a model ID or version. Never leave the model unset, since agents otherwise inherit the launcher's model.

- `haiku`: automation and mechanical work: running scripts, routine checks, formatting, renames, and documentation or instruction edits.
- `sonnet`: the default for everyday work: bug fixes, including finding their cause, small features and well-scoped code changes.
- `opus`: only clearly hard work: large or cross-component redesigns, architecture and design, full audits, and bugs a `sonnet` attempt failed to fix.

Pick the lowest level that can do the task. When unsure, use `sonnet`.

## Session defaults

- Start every session from fresh `origin/dev`. Act as lead unless launched as a worker.
- The owner authorizes direct integration into `dev`: one integrator agent rebases each checked increment onto the latest `origin/dev`, runs the targeted local checks for the increment (touched crates' tests and fast checks; never full suites, since PR CI tests them) and fast-forward pushes it to `dev`. Never force-push `dev`. Pull requests remain `dev` to `main` only.
- Never run full suites (`just verdict`, `just gate`, `just gate --changed`, `just check`, `just full`); run only targeted local tests and checks. PR CI is where the full suite runs.
- Workers commit on their own worktree branch and push with `git push origin HEAD:<target>`. Never check out, reset or move the lead's branch from a worktree.
- Cloud containers may lack `just` or Nix. Install `just` with `cargo install just --locked`. If Nix is missing, report which targeted checks could not run instead of skipping them silently.
- Measure GPU work with the project's Mesa software renderer (lavapipe) through `just stress`. Report results as GPU work under lavapipe, never as physical GPU gains.
- Desktop (DE) scope for performance work is defined in [performance](docs/development/performance.md#desktop-scope).
