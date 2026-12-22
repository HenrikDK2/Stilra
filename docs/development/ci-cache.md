# Evaluate CI caches

What CI caches, and how to prove a cache pays off.

## Measure

Compare cold, warm and uncached runs with matching source, compiler, paths, runner and instrumentation. Count restore, preparation, verification, compression, upload, publication and storage in whole-job costs, using [CI measurements](ci-performance.md) and Actions timestamps. Failed workloads cannot establish passing end-to-end savings. Measure net savings, transfer and storage bytes with equivalent workloads; preserve embedded revision identity and required tests.

## Cachix and Nix

Nix pulls from `https://stilra.cachix.org` (`flake.nix` `nixConfig`; `cloud-nix-prep` writes it to nix.conf). CI pushes only on staging and main, with the `CACHIX_AUTH_TOKEN` secret; without it the action only pulls. The dev shell closure is cached for local and container use, not CI: 2.6 GB exceeds Actions limits, and PR-writable caches stay untrusted.

## Session Nix closure

- `components` shards dry-run their flake check and build only derivations missing from every substituter.
- `session` substitutes the driver closure (Nix verifies each NAR hash and signature) and builds what is missing, so a tokenless run is correct, only slower.
- Third-party crates come from the `stilra-dependencies` layer (`nix/packages.nix`); component sources are scoped, so an edit rebuilds only its components.
- It needs Nix 2.33+ and SQLite 3.37+, validates the store before building, and checks closure identity, database integrity and recursive contents after. An output link roots the driver during garbage collection. Every attempt runs the full live KVM session; `session-cache.json` records sizes, timings and references.

## Cargo caches

`.target` and `~/.cargo` are keyed on `Cargo.lock`, toolchain files and commit, with restore keys for the nearest earlier build. Fast-tier lint saves one only when none matches its lockfile and toolchain; fast-tier tests never save. `stilra-dev stamp-sources` ages only files whose git blob ids match the manifest saved with the cache, so changed files rebuild. The 10 GB repository limit evicts the oldest entries; `policy` reports usage.

sccache and a separate dependency cache were not faster warm; measure before adding either. Linking: [build speed](build-speed.md).
