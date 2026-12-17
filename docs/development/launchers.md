# Developer launcher preparation

[Native setup](README.md) follows CI’s Just version.

## Host tools

`stilra-dev`, `stilra-hot`, `stilra-bench` and `stilra-launch` execute Cargo's selected artifact, including custom targets. Nonempty `STILRA_*_BIN` overrides bypass preparation. The validator is the std-only [launcher](../../tools/launcher) crate: `tools/scripts/dev/lib/launcher` compiles it with plain `rustc` into `~/.cache/stilra-launcher` (or `$XDG_CACHE_HOME`), keyed by the SHA-256 of its sources. `just check-docs` and `just agent-context` always validate, ignoring overrides.

Validation records worktree, inputs, compiler contents and executable identity. Warm runs scan the inventory once, locked. Only supported pinned graphs and configurations skip Cargo. Unsupported compiler or dependency reuse stops validation. Rebuild only untrusted development artifacts, preserving releases.

## Nix preparation

`dev` serializes generation and sourcing, checks the GC-root profile, and unlocks before caller execution. Named inputs include symlink targets and contents. Failed or cancelled preparation leaves no environment; changed inputs retry once.

`cloud-nix-prep` serializes preparation. Its version 2 manifest records locked GitHub inputs and archive sources from the full recursive derivation graph, including realized sources. Warm reuse validates all recorded paths. Failed queries, mismatched outputs and changing inputs block completion. `dev` runs `shallow-share`, copying a shallow clone's `shallow` file into linked worktree gitdirs; Nix otherwise fails with missing git objects.

## Native caches and worktrees

Canonical worktree paths isolate caches; aliases share them. Explicit targets stay private. Cloud setup preserves checkout timestamps.

`seed-target` records revisions and retries incomplete preparation. It skips busy caches, primary checkouts and private targets. Rerun directly if the shell hook misses it.

The cloud scripts (`cloud-env`, `cloud-setup`, `doctor`, `agent-guest` and siblings) wrap `stilra-dev` subcommands. `seed-target` builds `stilra-launch` outside the worktree target.

Native ZIP tests require trusted root-owned `bsdtar` for encryption and PATH for extraction. On non-Nix Debian 13 amd64, `tools/scripts/dev/dev tools/scripts/dev/agent-guest zip` downloads dependencies and tests passwords in offline QEMU without host root or KVM.

## Sandbox dependencies

Preparation and read-only mounts share the resolved Cargo home: nonempty `CARGO_HOME`, inherited `HOME/.cargo`, or account home. Relative paths resolve from the repo.

Each preparation runs locked offline fetch, with one visible online retry for ordinary failure. Interruption stops preparation; old fetch stamps are ignored.

Private profile creation retries only collisions.

## Private sessions

Runtime directories require caller ownership and mode `0700` before control access. Stale-state removal errors prevent startup. Publication failures terminate the owned WM with bounded reaping, preserving diagnostics.

[Launcher tests](../../tools/launch/tests) cover Cargo exits for direct and Rustup compilers. Verify [sandbox](testing.md#harness) and Nix integration separately.

Prebuilt downloads and the `stilra-hot` split: [prebuilt tools](prebuilt-tools.md).
