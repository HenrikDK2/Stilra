# CI cache experiments

Historical native compilation cache trials; the current policy is in [CI cache](ci-cache.md).

## Native compilation experiments

The 136 MB dependency cache was removed: [eight WM runs](https://github.com/HenrikDK2/Stilra/actions/runs/49351232557) retained 523
passes and six existing ignores, but whole-job medians were 125s uncached and
133s warm; setup/instrumentation confounded attribution.

The temporary [sccache trial](https://github.com/HenrikDK2/Stilra/actions/runs/49389839459)
also retained 523 passes and six existing ignores, with 118 misses/writes followed
by 118 same-revision hits. Both historical trial jobs failed an observer check
on one compiler rejection; real feature probes can reject successfully handled
capabilities. Different CPU models prevent causal whole-job comparisons.
