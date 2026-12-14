# Developer launcher preparation

Use the [development environment](README.md) for developer tools, caches and private sessions.

## Host tools

`stilra-dev`, `stilra-bench` and `stilra-launch` execute Cargo's selected artifact, including custom targets. Nonempty `STILRA_*_BIN` overrides bypass preparation. Arguments and caller directory are preserved.

Validation records worktree, inputs, compiler and executable identity. Warm execution scans the full inventory once under lock. Only the supported pinned graph and configuration skip Cargo; other configurations require validation. Compiler contents bind artifact ownership. Untrusted artifacts require scoped development rebuilding, preserving unrelated and release outputs. Unsupported compiler or dependency reuse stops validation. Successful no-op validation updates the marker.

## Nix preparation

`dev` serializes generation and sourcing, checks the GC-root profile, and unlocks before caller execution. Named inputs include symlink targets and contents. Failed or cancelled preparation leaves no new environment; changed inputs retry once.

`cloud-nix-prep` serializes preparation. Its version 2 manifest records locked GitHub inputs and archive sources from the complete recursive derivation graph, including realized sources. Warm reuse validates every recorded path together. Failed queries, mismatched outputs and changing inputs cannot publish completion. Legacy stamps require discovery.

## Native caches and worktrees

Native caches use canonical worktree paths: aliases reuse caches; separate worktrees stay isolated. Explicit target settings preserve private outputs.

Cloud setup preserves checkout timestamps; unverified restored artifacts may need rebuilding.

`seed-target` records revisions and retries incomplete preparation. Busy caches are skipped. Primary checkouts and private targets skip bootstrap. The current shell hook can miss retries; rerun the script directly.

## Sandbox dependencies

Preparation and read-only mounts share the resolved Cargo home: nonempty `CARGO_HOME`, inherited `HOME/.cargo`, or account home. Relative paths resolve from the repository.

Each preparation runs locked offline fetch, with one visible online retry for ordinary failure. Interruption stops preparation; old fetch stamps are ignored.

Private profile-directory creation retries collisions and reports other errors immediately.

## Private sessions

Runtime directories require caller ownership and mode `0700` before control access. Stale-state removal errors prevent startup. Publication failures terminate the owned WM with bounded reaping and preserve diagnostics.

[Launcher tests](../../tools/launch/tests) use Cargo compiler selectors with direct and Rustup toolchains. Fixtures do not establish [sandbox](testing.md#harness) or Nix integration.
