# Shared shell rules

Applies to shell-enabled agents.

- **Peek before read:** run `bin/peek` (`outline`, `symbol`, `uses`, `find`, `section`) or `bin/diff` first; read only needed lines with `offset`/`limit` or the host’s equivalent.
- **OpenCode shell restrictions.** `cat`, `sed`, `head`, and `tail` are denied anywhere in a shell command. Use the scoped tools above. Respect the active host’s restrictions.
- **Cargo & Just:** run only as `bin/run cargo ...` or `bin/run just ...`. The wrapper uses Nix when available and runs directly otherwise. Failure summaries are capped at 60 lines.
