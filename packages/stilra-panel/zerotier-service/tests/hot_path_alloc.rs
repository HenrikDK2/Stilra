//! Zero-allocation hot-path verification for ZeroTier lookup, neighbor filtering,
//! ID parsing/formatting, and interface validation.

use panel_zerotier_service::{bench_api::BenchFixture, valid_id};
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn zerotier_hot_lookups_and_neighbor_filter_allocate_zero() {
    let fixture = BenchFixture::new(64);
    let mut node_buf = [0u8; 10];

    let allocs = count_allocs(|| {
        for _ in 0..8 {
            assert_eq!(fixture.bench_nicknames_lookup(), 32);
            assert_eq!(fixture.bench_neighbors_usable(), 64);
            assert!(valid_id("8056c2e21c000001"));
            assert!(!valid_id("not-a-network"));
            assert!(stilra_network_api::valid_interface("zt0"));
            assert!(!stilra_network_api::valid_interface("../etc"));
            let formatted =
                stilra_network_api::zerotier::format_node_id(0x1234abcdef, &mut node_buf);
            assert_eq!(formatted, "1234abcdef");
            assert_eq!(
                stilra_network_api::zerotier::parse_node_id(formatted),
                Some(0x1234abcdef)
            );
        }
    });

    assert_eq!(
        allocs, 0,
        "ZeroTier lookup, neighbor filtering, and ID helpers must allocate zero bytes, got {allocs} allocs"
    );
}
