//! Zero-allocation hot-path verification for `panel-zerotier-model` lookups,
//! ID parsing/formatting, and latency window calculations.

use panel_zerotier_model::{
    mac,
    metrics::Peer,
    names::accepts,
    nicknames::Nicknames,
    parse::{valid_device_id, valid_interface},
    valid_id,
};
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
fn model_hot_lookups_and_parsers_allocate_zero() {
    let dir = std::env::temp_dir().join(format!("stilra-zt-model-alloc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("nicknames");
    std::fs::write(&file, "1234abcdef\tWorkstation\n00000000ab\tServer\n").unwrap();
    let nicknames = Nicknames::at(Some(file));
    std::fs::remove_dir_all(&dir).unwrap();

    let earlier = Peer {
        alive: 2,
        dead: 0,
        latency_sum: 100,
        latency_count: 10,
        received: 50,
    };
    let current = Peer {
        alive: 2,
        dead: 0,
        latency_sum: 160,
        latency_count: 12,
        received: 60,
    };
    let mut buf = [0u8; 10];

    let allocs = count_allocs(|| {
        for _ in 0..16 {
            assert_eq!(nicknames.get("1234ABCDEF"), Some("Workstation"));
            assert_eq!(nicknames.get("1234abcdef"), Some("Workstation"));
            assert_eq!(nicknames.get("fffffffffe"), None);
            assert_eq!(current.latency_ms(Some(&earlier)), Some(30));
            assert!(valid_id("8056c2e21c000001"));
            assert!(valid_device_id("1234abcdef"));
            assert!(valid_interface("zt0"));
            assert!(accepts('a', 0));
            assert_eq!(mac::network("8056C2E21C000001"), Some(0x8056c2e21c000001));
            assert_eq!(mac::format_node(0x1234abcdef, &mut buf), "1234abcdef");
        }
    });

    assert_eq!(
        allocs, 0,
        "panel-zerotier-model hot lookups/parsers must allocate zero bytes, got {allocs} allocs"
    );
}
