# Developer launcher preparation

How scripts build and cache the developer tools. [Setup](README.md) follows CI's Just version.

## Host tools

`stilra-dev`, `stilra-bench` and `stilra-launch` run the artifact Cargo selected, including custom targets. A nonempty `STILRA_*_BIN` override skips preparation, except for `just check-docs`, which always validates.

The validator, the std-only [launcher](../../tools/launcher) crate, is compiled with plain `rustc` (`tools/scripts/dev/lib/launcher`) into `~/.cache/stilra-launcher` or `$XDG_CACHE_HOME`. Only supported pinned graphs and configurations skip Cargo; unsupported compiler or dependency reuse stops validation. Rebuild only untrusted development artifacts, preserving releases.

## Nix preparation

`dev` checks the GC-root profile and unlocks before the caller runs. Failed or cancelled preparation leaves no environment. `cloud-nix-prep` keeps existing configuration and aborts on read errors. `dev` runs `shallow-share` for linked worktrees of a shallow clone; without it Nix misses git objects.

## Native caches and worktrees

Canonical checkout keys over 230 bytes are hashed. Explicit targets stay private. `seed-target` skips busy caches, primary checkouts, private targets and configs naming a linker path, and builds `stilra-launch` outside the worktree target. Cloud scripts (`cloud-env`, `doctor` and siblings) wrap `stilra-dev` subcommands.

Native ZIP tests need a trusted root-owned `bsdtar` for encryption and one on `PATH` for extraction. On non-Nix Debian 13 amd64, `tools/scripts/dev/dev tools/scripts/dev/agent-guest zip` tests passwords in offline QEMU without host root or KVM.

## Sandbox dependencies

The sandbox uses the resolved Cargo home (nonempty `CARGO_HOME`, `HOME/.cargo`, or the account home; relative paths resolve from the repo). The checkout keeps its host path (alias `/workspace`), so host and sandbox share builds. Preparation fetches offline and locked, with one visible online retry.

## Private sessions

Runtime directories require caller ownership and mode `0700`. Cleanup checks PID and start token; a failed publication terminates the owned WM and keeps diagnostics.

[Launcher tests](../../tools/launch/tests) cover direct and Rustup Cargo exits; verify the [sandbox](testing.md#harness) and Nix separately. See [prebuilt downloads](prebuilt-tools.md) and [developer tools](devtools.md).
