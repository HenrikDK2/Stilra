# Evaluate CI caches

What CI caches and how to prove a cache pays off.

## Measure

Compare cold, warm and uncached runs with matching source, compiler, paths, runner and instrumentation. Count restore, verification, compression, upload and storage in whole-job costs. [Measurements](ci-performance.md) and Actions timestamps expose boundaries. Failed workloads cannot establish passing end-to-end savings.

## Dev shell closure

Cached for local and container use, not in CI: 2.6 GB exceeds Actions limits, and PR-writable caches stay untrusted.

## Cachix binary cache

Nix pulls from `https://stilra.cachix.org` (`flake.nix` `nixConfig`; `cloud-nix-prep` writes it to nix.conf). CI pushes only on staging and main, using the `CACHIX_AUTH_TOKEN` secret; without it the action only pulls.

## Session Nix closure

- `components` shards dry-run their flake check and build only derivations missing from every substituter. The Cachix action pushes them on staging and main.
- `session` substitutes the driver closure (Nix verifies each NAR hash and signature) and builds what is still missing, so a tokenless run stays correct, only slower.
- Third-party crates come from the `stilra-dependencies` layer (`nix/packages.nix`). Component sources are scoped, so an edit rebuilds only its components.
- Artifacts and Actions caches no longer carry store paths.

The session job needs Nix 2.33+ and SQLite 3.37+. It validates the store before building; afterwards it checks closure identity, database integrity and recursive contents. An output link roots the driver during garbage collection. Every attempt runs the full live KVM session. `session-cache.json` records sizes, timings and references.

## Native compilation

A 136 MB dependency cache and sccache were not faster warm (125s uncached, 133s warm) and were removed.

The `.target` and `~/.cargo` caches are keyed on `Cargo.lock`, the toolchain files and the commit, with restore keys for the nearest earlier build. Fast-tier lint saves one only when none matches its lockfile and toolchain. Fast-tier tests never save: their near-empty `dev` cache became dev-build's newest fallback (a 246 s cold build).

Cargo trusts file times, so `stilra-dev stamp-sources` ages only files whose git blob ids match the manifest saved with the cache; changed files stay new and rebuild. The 10 GB repository limit evicts the oldest entries; `policy` reports usage. Measure net savings, transfer and storage bytes with equivalent workloads; preserve embedded revision identity and required tests.

Dev profiles keep line tables only, none for dependencies. The dev shell links dev-profile binaries with wild (mold fallback; release with mold).
