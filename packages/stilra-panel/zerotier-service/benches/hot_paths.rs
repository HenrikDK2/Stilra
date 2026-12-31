//! Microbenchmarks for ZeroTier parse, metrics, nicknames, neighbors, and live peer refresh.
//! Run with `cargo bench -p panel-zerotier-service --bench hot_paths -- --counters`.

use panel_zerotier_service::bench_api::BenchFixture;
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let mut fixture = BenchFixture::new(64);

    bench.run("zerotier/metrics_parse_64", || {
        black_box(fixture.bench_metrics_parse())
    });

    bench.run("zerotier/nicknames_lookup_64", || {
        black_box(fixture.bench_nicknames_lookup())
    });

    bench.run("zerotier/neighbors_usable_64", || {
        black_box(fixture.bench_neighbors_usable())
    });

    bench.run("zerotier/parse_status_16", || {
        black_box(fixture.bench_parse_status())
    });

    bench.run("zerotier/live_peers_64", || {
        black_box(fixture.bench_live_peers())
    });
}
