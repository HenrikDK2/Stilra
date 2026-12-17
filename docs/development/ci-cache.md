# Evaluate CI caches

Compare cold, warm and uncached runs with matching source,
compiler, paths, runner and instrumentation. Include restore, verification,
compression, upload and storage in whole-job costs. [Measurements](ci-performance.md)
and Actions timestamps expose boundaries. Failed workloads cannot establish
passing end-to-end savings.

## Dev shell closure

Local and container use, not CI: 2.6 GB exceeds Actions limits; PR-writable caches stay untrusted.

## Cachix binary cache

Nix pulls from `https://stilra.cachix.org` (`flake.nix` `nixConfig`; `cloud-nix-prep` writes it to
nix.conf). CI pushes only on staging and main, using the `CACHIX_AUTH_TOKEN` secret; without it
the action only pulls.

## Session Nix trial

Each `components` shard hands its closure to the `session` job as an artifact and keeps it in
an Actions cache keyed on the lock files and `nix/`, so the next push imports the dependency
layer before building. Derivations determine reusable outputs.
GitHub ref permissions establish producer trust: key names grant no access.

Require Nix 2.33+, SQLite 3.37+ and a Node24-capable runner. Before building,
validate database integrity and every store path's content. This detects
corruption, not a producer controlling both contents and hashes. Failure blocks
dependent work.

Every attempt runs the full live KVM session. Cache built components only;
exclude workspace receipts, pass markers, VM disks and credentials. An output
link roots the driver during garbage collection. The session job checks closure
identity, database integrity and recursive contents after importing.

`session-cache.json` records sizes/timings/references; action logs supply compressed bytes
and transfers. Require actual fresh-runner restoration: save warnings can conceal
failure. No quota, purge permission or main-branch warming changes. Retention and
net savings remain under measurement.

## Native compilation experiments

Earlier trials of a 136 MB dependency cache and sccache were not faster warm (125s uncached,
133s warm) and were removed. The `.target` and `~/.cargo` caches are keyed on `Cargo.lock`,
the toolchain files and the commit, with restore keys for the nearest earlier build. Cargo
trusts file times, so `stilra-dev stamp-sources` ages only files whose git blob ids match the
manifest saved with the cache; changed files stay new and rebuild. The 10 GB repository limit
evicts the oldest entries; `policy` reports usage. Measure net savings, transfer and storage
bytes with equivalent workloads; preserve embedded revision identity and required tests.

Dev profiles keep line tables only, none for dependencies; the dev shell links dev-profile binaries with wild (mold fallback; release with mold).
