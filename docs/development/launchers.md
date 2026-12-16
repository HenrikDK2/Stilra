# Developer launcher preparation

[Native setup](README.md) follows CI’s Just version.

## Host tools

`stilra-dev`, `stilra-bench` and `stilra-launch` execute Cargo's selected artifact, including custom targets. Nonempty `STILRA_*_BIN` overrides bypass preparation. `just check-docs` and `just agent-context` always validate, ignoring overrides.

Validation records worktree, inputs, compiler contents and executable identity. Warm runs scan the inventory once under lock. Only supported pinned graphs and configurations skip Cargo. Unsupported compiler or dependency reuse stops validation. Rebuild only untrusted development artifacts, preserving releases. Validation updates the marker.

## Nix preparation

`dev` serializes generation and sourcing, checks the GC-root profile, and unlocks before caller execution. Named inputs include symlink targets and contents. Failed or cancelled preparation leaves no new environment; changed inputs retry once.

`cloud-nix-prep` serializes preparation. Its version 2 manifest records locked GitHub inputs and archive sources from the complete recursive derivation graph, including realized sources. Warm reuse validates every recorded path together. Failed queries, mismatched outputs and changing inputs cannot publish completion. Recheck legacy stamps.

## Native caches and worktrees

Canonical worktree paths isolate caches while sharing aliases. Explicit targets keep outputs private. Cloud setup preserves checkout timestamps. Rebuild unverified artifacts as needed. `just tool prune-targets` also deletes shared Mesa and fontconfig cache keys except the newest and those used within `--hours`.

`seed-target` records revisions and retries incomplete preparation. It skips busy caches, primary checkouts and private targets. Rerun directly if the shell hook misses a retry.

Native ZIP tests require trusted root-owned `bsdtar` for encryption and PATH access for extraction. On non-Nix Debian 13 amd64, `scripts/dev/dev scripts/dev/agent-guest zip` downloads dependencies and tests passwords in offline QEMU without host root or KVM.

## Sandbox dependencies

Preparation and read-only mounts share the resolved Cargo home: nonempty `CARGO_HOME`, inherited `HOME/.cargo`, or account home. Relative paths resolve from the repository.

Each preparation runs locked offline fetch, with one visible online retry for ordinary failure. Interruption stops preparation; old fetch stamps are ignored.

Private profile creation retries only collisions.

## Private sessions

Runtime directories require caller ownership and mode `0700` before control access. Stale-state removal errors prevent startup. Publication failures terminate the owned WM with bounded reaping and preserve diagnostics.

[Launcher tests](../../tools/launch/tests) record Cargo exits across direct and Rustup compiler selection. Verify [sandbox](testing.md#harness) and Nix integration separately.
