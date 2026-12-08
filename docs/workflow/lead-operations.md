# Lead operations — lookup only

## Review
- Inspect the exact artifact personally in its private workspace and intended viewer. Verify the complete flow, native scale and edge cases.
- Return defects and recheck replacements. Present one passing, hash-matched artifact at a time with a reopen link. Owner approves new designs.

## Session review and cleanup
- Use `just session-digest <branch> [agent-id [leads|entry]]`; review all assignments, failed attempts and replacements before cleanup.
- Separate resolved findings, open work, avoidable rework and necessary verification. Reconcile all sessions and disclose missing evidence. Convert evidenced recurring failures into one canonical instruction or check; review changes before publishing.
- Record each agent with integer `turn`, `finding`, `action` and `outstanding` in `just session-review <branch> <sha> <findings.json>`. Cleanup requires valid citations and no outstanding work; new prompts invalidate the old handoff.
- `just cleanup-list` previews; `just cleanup-apply` retries eligible assignments. Startup and verified merge/handoff also sweep. Preserve `refs/stilra/assignments/`.
- Hold shared, dirty, locked, protected, upstream-tracking or open-terminal workspaces. Preserve tracked/untracked files and artifacts; unknown ignored files move to the common Git artifact directory, disposable caches may be deleted.
- Keep evidence outside the worktree and Cargo cache directories. Legacy assignments require verified ownership and fresh handoff.

### Verify assignment cleanup

```sh
nix develop -c nix shell nixpkgs#nodejs_24 -c npm install --prefix .target/agent-cleanup-paseo @getpaseo/cli@0.20.0
nix develop -c nix shell nixpkgs#nodejs_24 nixpkgs#git nixpkgs#procps -c scripts/dev/sandbox env PASEO_CLI=/workspace/.target/agent-cleanup-paseo/node_modules/.bin/paseo python3 scripts/dev/test-agent-cleanup.py
```
