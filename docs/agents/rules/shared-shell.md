# Shared shell rules

Applies to shell-enabled agents.

- **Peek before read:** run `bin/peek` (`outline`, `symbol`, `uses`, `find`, `section`) or `bin/diff` first; call `read` with tight `offset`/`limit` only on needed lines.
- **Denied commands:** `cat`, `sed`, `head`, and `tail` are denied anywhere in a shell command. If a call is refused, rewrite and retry—never stop.
- **Cargo & Just:** run only as `bin/run cargo ...` or `bin/run just ...` (enters Nix shell, failures cap at 60 lines).
