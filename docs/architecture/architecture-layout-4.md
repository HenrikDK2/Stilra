# Layout — part 4

```
scripts/             thin entry points; every command with logic is `stilra-dev` or `stilra-bench`
  dev/               shell wrappers (`dev` dev shell, `ctx`, `read`, `explore`, `layout`, `merge`, ... each `exec stilra-dev NAME`), `session` & `sandbox` private sessions, `cloud-setup`, `tty-check`
  hooks/             `run.sh` hook launcher, `commit-msg`, `strip-attribution`; the hooks are `stilra-dev hook NAME`
  checks/            lint data only (baselines, allowlists, caps, dependency register, shader pin); the checks are `tools/dev`
nix/                 package, NixOS & Home Manager modules, VM test (`nix/tests/session.nix`)
bench/dependency-bench/  own-versus-library benches, standalone workspace
docs/                behavior, architecture, testing, performance, workflow, nix
.agents/             plans and decisions (the lead's handoff); never product docs
```

The repository holds no Python except the NixOS VM test helpers in `nix/tests` (`directory_events.py`, `log_guard.py`, `problems.py`).
