# Layout — part 4

[Development environment](../development/dev-shell.md).

```text
scripts/             thin wrappers; logic in stilra-dev/stilra-bench
  dev/               dev shell, ctx/read/explore/layout wrappers, private session/sandbox, cloud-setup, tty-check
  checks/            lint baselines/allowlists/caps, dependency register, shader pin; checks implemented in tools/dev
nix/                 packages, NixOS/Home Manager modules, VM test: nix/tests/session.nix
  sunity-cursors.nix  compositor cursor theme
  rust-toolchain.toml  pinned Rust toolchain
docs/               behavior, architecture, testing, development, Nix
  architecture/limitations.md  known implementation gaps and hardware limits
```

Root manifests/locks define Cargo and Nix inputs; `README.md` and `LICENSE.md` describe the project and terms. Python files are NixOS VM helpers: `directory_events.py`, `log_guard.py`, `problems.py` under `nix/tests/`.

`AGENTS.md` is shared agent guidance; `CLAUDE.md` imports it. Native compaction settings live in `.codex/config.toml` and `.claude/settings.json`. The [agent workflow](../development/agent-workflow.md) describes separate role policies and scoped documentation loading through `tools/dev`.
