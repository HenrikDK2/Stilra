# Developer launcher preparation

Use [CI’s Just version](README.md).

## Host tools

`stilra-dev`, `stilra-bench` and `stilra-launch` run the artifact Cargo selected, including custom targets. A nonempty `STILRA_*_BIN` override skips preparation, except for `just check-docs`, which always validates.

Plain `rustc` builds the [launcher](../../tools/launcher) under `$XDG_CACHE_HOME/stilra-launcher` (default `~/.cache/stilra-launcher`). Only supported pinned graphs and configurations skip Cargo. Unsupported compilers or dependencies stop validation. Keep releases intact.

Validated tools use `stilra-host`, which inherits `dev` inside the selected Cargo target and build directories. Refreshes can clean unverified tool packages there while nextest continues running previously discovered tests. The launched command keeps its own profile.

Checkouts reuse verified `run` and `kit` binaries keyed by source, configuration and compiler. `STILRA_TOOL_STORE=0` disables sharing.

## Nix preparation

`dev` checks the GC-root profile and unlocks before the caller runs. Failed or cancelled preparation leaves no environment. `cloud-nix-prep` keeps existing configuration and aborts on read errors. `dev` runs `shallow-share` for linked worktrees of a shallow clone; without it Nix misses git objects.

## Native caches and worktrees

Local Nix builds (`just build-dev`, `just run cargo …`, `tools/scripts/dev/dev cargo …`) share eligible debug registry libraries through sccache. Workspace builds stay incremental. Automatic caching skips compiler overrides in Cargo configuration or the environment and commands using `--config`. `STILRA_SCCACHE=0` disables sharing. CI and native cloud opt in with `STILRA_SCCACHE=deps`.

Canonical checkout keys over 230 bytes are hashed. Explicit targets stay private. `seed-target` skips busy caches, primary checkouts, private targets and configs naming a linker path, and builds `stilra-launch` outside the worktree target. Cloud scripts (`cloud-env`, `doctor` and siblings) wrap `stilra-dev` subcommands.

Native ZIP tests need a trusted root-owned `bsdtar` for encryption and one on `PATH` for extraction. On non-Nix Debian 13 amd64, `tools/scripts/dev/dev tools/scripts/dev/agent-guest zip` tests passwords in offline QEMU without host root or KVM.

## Sandbox dependencies

The sandbox uses the resolved Cargo home (nonempty `CARGO_HOME`, `HOME/.cargo`, or the account home; relative paths resolve from the repo). The checkout keeps its host path (alias `/workspace`), so host and sandbox share builds. Preparation fetches offline and locked, with one visible online retry.

## Private sessions

Runtime directories require caller ownership and mode `0700`. Cleanup checks PID and start token; a failed publication terminates the owned WM and keeps diagnostics.

[Launcher tests](../../tools/launch/tests) cover direct and Rustup Cargo exits; verify the [sandbox](testing.md#harness) and Nix separately. See [prebuilt downloads](prebuilt-tools.md) and [developer tools](devtools.md).
