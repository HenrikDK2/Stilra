# Layout — part 4

```
scripts/             thin wrappers; command logic in `stilra-dev`/`stilra-bench`
  dev/               shell wrappers (`dev` shell, `ctx`, `read`, `explore`, `layout`, `merge`, ... `exec stilra-dev NAME`), private `session`/`sandbox`, `cloud-setup`, `tty-check`
  hooks/             `run.sh` hook launcher, `commit-msg`, `strip-attribution`; hooks: `stilra-dev hook NAME`
  checks/            lint data (baselines, allowlists, caps, dependency register, shader pin) only; checks in `tools/dev`
nix/                 package, NixOS & Home Manager modules, VM test (`nix/tests/session.nix`)
docs/                behavior, architecture, testing, performance, workflow, nix
  workflow/handoff.md  active work/verification; history in git
```

Python only in NixOS VM test helpers: `nix/tests` (`directory_events.py`, `log_guard.py`, `problems.py`).
