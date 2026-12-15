# Stilra

**This project is for personal use, is unstable, and is written entirely by AI.**

Stilra is a tiling Wayland desktop for Linux, written in Rust. It includes a
compositor, launcher, panel, file manager and desktop utilities. Windows tile
across ten workspaces or float freely; X11 apps run through XWayland. Live hardware
currently supports one connected display.

## Try it

You need x86_64 Linux, Nix with flakes, and a Vulkan GPU or Mesa's lavapipe renderer.

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Then run `stilra-session` from a local TTY. Read [installation](docs/usage/install.md)
for display-manager, terminal and lock-screen setup.

## Develop

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
```

The shell provides the pinned tools and shows common commands when you enter it.
Run these from the repository root:

| Task | Command |
| --- | --- |
| Check tools and dependencies | `just doctor` |
| Build the development compositor | `just build-dev` |
| Build and test affected code | `just verdict` |
| Check your change before submitting | `just gate --changed` |
| Check documentation | `just check-docs` |
| See all commands | `just --list` |

See [development](docs/development/README.md) for setup and [checks](docs/development/checks.md) for coverage.

Agent worktrees under `.claude/worktrees/` are git-ignored.

## Profile and stress-test

Inside the development shell:

```sh
just stress main
just stress HEAD --runs 1 -- --rounds 1
```

`main` fetches the remote branch and runs three isolated release captures. `HEAD`
tests your current commit, excluding uncommitted changes. Captures, logs and a ZIP
are saved under `.target/stress/`.

`just bench-stress --hidden-workspace` checks window retention; see the [workload guide](docs/development/hidden-workspaces.md).

For a running, installed Stilra desktop, `stilra-profile record 30s` records a
profile. The [profiling guide](docs/development/profiling.md) explains saved reports,
CPU and memory evidence, and measurement limits.
Follow the [optimization guide](docs/development/performance.md) for comparing improvements.

## More help

[CLI](docs/usage/cli.md) · [All documentation](docs/README.md) ·
[Documentation rules](docs/development/documentation.md) · [AI workflow](docs/agents/README.md).
Agents start with [AGENTS.md](AGENTS.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). Redistribute with the license terms
(or their URL) and this notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
