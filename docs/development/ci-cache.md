# Evaluate CI caches

Compare cold, warm and uncached runs with matching source,
compiler, paths, runner and instrumentation. Include restore, verification,
compression, upload and storage in whole-job costs. [Measurements](ci-performance.md)
and Actions timestamps expose boundaries. Failed workloads cannot establish
passing end-to-end savings.

## Dev shell closure

Local and container use, not CI: 2.6 GB exceeds Actions limits; PR-writable caches stay untrusted.

## Session Nix trial

Only the Agent VM session job uses the pinned Nix cache action. Its key combines
driver derivation, branch, platform, installed Nix version and policy epoch;
fallbacks stay within that branch prefix. Derivations determine reusable outputs.
GitHub ref permissions establish producer trust: key names grant no access.

Require Nix 2.33+, SQLite 3.37+ and a Node24-capable runner. Before building,
validate database integrity and every store path's content. This detects
corruption, not a producer controlling both contents and hashes. Failure blocks
dependent work.

Every attempt runs the full live KVM session. Cache the driver and dependencies;
exclude workspace receipts, pass markers, VM disks and credentials. An output
link roots the driver during garbage collection. After successful live proof,
check closure identity, database integrity and recursive contents before saving.

`session-cache.json` records sizes/timings/references; action logs supply compressed bytes
and transfers. Require actual fresh-runner restoration: save warnings can conceal
failure. No quota, purge permission or main-branch warming changes. Retention and
net savings remain under measurement.

## Native compilation experiments

The 136 MB dependency cache was removed: [eight WM runs](https://github.com/HenrikDK2/Stilra/actions/runs/49351232557) retained 523
passes and six existing ignores, but whole-job medians were 125s uncached and
133s warm; setup/instrumentation confounded attribution.

The temporary [sccache trial](https://github.com/HenrikDK2/Stilra/actions/runs/49389839459)
also retained 523 passes and six existing ignores, with 118 misses/writes followed
by 118 same-revision hits. Both historical trial jobs failed an observer check
on one compiler rejection; real feature probes can reject successfully handled
capabilities. Different CPU models prevent causal whole-job comparisons.

The trial and its exclusive helpers were removed from the merge candidate.
Native verification remains uncached. Cross-revision input correctness, net
resource savings, transfer/storage bytes and aggregate peak memory remain
unproved. Reconsider caching only with equivalent-workload measurements and
verified invalidation; preserve real embedded revision identity and required tests.

Dev profiles keep line tables only, none for dependencies; the dev shell links with mold.
