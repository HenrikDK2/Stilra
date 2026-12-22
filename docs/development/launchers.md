# Developer launcher preparation

How scripts build and cache tools. [Setup](README.md) follows CI's Just version.

## Host tools

`stilra-dev`, `stilra-bench` and `stilra-launch` run the artifact Cargo selected, including custom targets. A nonempty `STILRA_*_BIN` override skips preparation; `just check-docs` ignores overrides and always validates.

`tools/scripts/dev/lib/launcher` compiles the std-only [launcher](../../tools/launcher) validator with plain `rustc` into `~/.cache/stilra-launcher` (or `$XDG_CACHE_HOME`), keyed by its sources' SHA-256. It records worktree, inputs, compiler contents and executable identity. Warm runs scan the inventory once, locked. Only supported pinned graphs and configurations skip Cargo; unsupported compiler or dependency reuse stops validation. Rebuild only untrusted development artifacts, preserving releases.

## Nix preparation

`dev` serializes generation and sourcing, checks the GC-root profile, then unlocks before the caller runs. Named inputs include symlink targets and contents. Failed or cancelled preparation leaves no environment; changed inputs retry once.

`cloud-nix-prep` keeps existing configuration, aborting on read errors. Its serialized manifest records locked inputs and recursive derivation sources. Warm reuse validates all recorded paths. Failed queries, mismatched outputs and changing inputs block completion.

`dev` runs `shallow-share`, copying a shallow clone's `shallow` file into linked worktree gitdirs, or Nix misses git objects.

## Native caches and worktrees

Canonical checkout keys distinguish punctuation and resolve aliases; keys over 230 bytes are hashed. Explicit targets stay private. Cloud setup keeps checkout timestamps. Cloud scripts (`cloud-env`, `doctor` and siblings) wrap `stilra-dev` subcommands.

`seed-target` records revisions and retries incomplete preparation. It skips busy caches, primary checkouts, private targets and configs naming a linker path, and builds `stilra-launch` outside the worktree target.

Native ZIP tests need a trusted root-owned `bsdtar` for encryption and one on `PATH` for extraction. On non-Nix Debian 13 amd64, `tools/scripts/dev/dev tools/scripts/dev/agent-guest zip` downloads dependencies and tests passwords in offline QEMU without host root or KVM.

## Sandbox dependencies

Preparation and read-only mounts share one Cargo home: nonempty `CARGO_HOME`, inherited `HOME/.cargo`, or the account home. Relative paths resolve from the repo. The checkout keeps its host path (alias `/workspace`), so host and sandbox share builds.

Preparation fetches offline and locked, retrying online once, visibly. Interruption stops it; old fetch stamps are ignored. Private profile creation retries only collisions.

## Private sessions

Runtime directories require caller ownership and mode `0700` before access. Run cleanup checks PID and start token. Publication failures terminate the owned WM with bounded reaping, keeping diagnostics.

[Launcher tests](../../tools/launch/tests) cover direct and Rustup Cargo exits. Verify [sandbox](testing.md#harness) and Nix separately. See [prebuilt downloads](prebuilt-tools.md), [agent wrappers](devtools.md).
