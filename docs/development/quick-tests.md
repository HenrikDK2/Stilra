# Quick tests

Use `just test-crates --quick --list` to see the plan without building tests.
Run `just test-crates --quick` while editing. For changes since a revision, use
`just test-crates --quick --since origin/dev`. The default compares the working
tree against HEAD, or the last commit against its parent on a clean tree.
Untracked files count.

Owners and include readers run before their transitive consumers. Use `--near`
for just the first group. A failure stops the second group unless you pass
`--go-on`. Either failure still fails the command.

Each group uses one sandboxed nextest invocation. Previously failed names get
priority within the group, followed by changed modules. This keeps failures
visible without rebuilding dependents up front or spawning an extra replay.
Missing, stale or incomplete hints never exclude tests. Project nextest
overrides still apply. Tests retain process isolation and journey timeouts.

Only edits confined to existing integration test entry points reported by
Cargo, with no known include readers, can select individual test programs.
Shared helpers and ambiguous layouts keep the whole package and its consumers.
Shared build files, an uncertain graph or unknown ownership widen to the workspace.

Quick checks bypass the pass cache and leave the verdict baseline alone.
They cover neither doctests nor the independent desktop session gate.
Run the [full checks](checks.md) before review.

For a specific case, use `just test-crates -p PACKAGE -- --exact module::case`.
An empty match fails. Pass `--no-cache` to force a fresh run.
