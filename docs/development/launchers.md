# Developer launcher preparation

Run development commands from the repository root in the [development environment](README.md). These launchers prepare developer tools, build caches and isolated sessions.

## Nix preparation

`cloud-nix-prep` serializes preparation. Its version 2 completion manifest records all locked GitHub inputs and relevant archive sources from the installable's recursive derivation graph, including initially realized sources. Warm reuse validates every recorded store path in one batch. Failed queries, mismatched outputs and changing inputs cannot publish completion. Legacy stamps require discovery.

## Native caches and worktrees

Native cloud caches use canonical worktree paths. Symlink aliases reuse one cache; different worktrees stay isolated. Explicit `CARGO_TARGET_DIR` and `CARGO_BUILD_BUILD_DIR` settings preserve private measurement outputs.

`scripts/dev/seed-target` records the prepared Git revision and retries incomplete preparation. Busy Cargo caches are skipped; rerun after they unlock. The current shell hook can miss retries; invoke the script directly. Running from a primary checkout root or selecting a private target skips bootstrap. Explicit `STILRA_LAUNCH_BIN` overrides still execute.

## Sandbox dependencies

The sandbox uses nonempty `CARGO_HOME`, otherwise inherited `HOME/.cargo`, otherwise the account home. Relative paths resolve from the repository. Preparation and read-only registry mounts use the same resolved directory.

Each preparation runs `cargo fetch --locked --offline --quiet`; an ordinary failure gets one visible online retry. Interruption stops preparation. Failed preparation never establishes readiness. Existing fetch stamps are ignored. Already-built launches remain available when Cargo is absent.

Profile output directories remain private. Name collisions retry; other creation errors return immediately with their diagnostic.

## Private sessions

Existing runtime directories must belong to the caller and have mode `0700`. Invalid directories are rejected before control or state access; their permissions are not changed.

Stale-state removal errors prevent startup. If a ready WM cannot publish its process identity, startup kills and boundedly reaps that owned child, preserving the original error. Publication cleanup covers ordinary errors.

[Launcher tests](../../tools/launch/tests) cover preparation errors and private paths. [Testing prerequisites](testing.md#harness) still apply; command fixtures do not establish real Bubblewrap or Nix integration.
