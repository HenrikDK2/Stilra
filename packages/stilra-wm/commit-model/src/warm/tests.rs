use super::{MIN_DISCARD_BYTES, TRACKED_RESERVE, WarmPools};
use std::sync::Arc;
use stilra_sys::memory::{Mapping, anonymous_file};

fn resident_kib(map_len: usize) -> usize {
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
    let mut lines = smaps.lines();
    let wanted = format!("{} kB", map_len / 1024);

    while let Some(line) = lines.next() {
        if line.contains("r--s") && lines.next().is_some_and(|size| size.ends_with(&wanted)) {
            let rss = lines.find(|line| line.starts_with("Rss:")).unwrap();
            return rss.split_whitespace().nth(1).unwrap().parse().unwrap();
        }
    }

    panic!("mapping of {map_len} bytes not found");
}

#[test]
fn unread_pool_churn_reuses_tracking_space_without_a_timer() {
    let file = anonymous_file().unwrap();
    file.set_len(4096).unwrap();
    let mut warm = WarmPools::default();
    let survivor = Arc::new(Mapping::new(&file, 4096).unwrap());
    warm.track(&survivor);

    for _ in 0..1024 {
        let map = Arc::new(Mapping::new(&file, 4096).unwrap());
        warm.track(&map);
    }

    assert_eq!(Arc::weak_count(&survivor), 1);
    assert!(warm.pools.len() <= TRACKED_RESERVE);
}

#[test]
fn memory_observation_keeps_read_flags_and_pool_owners() {
    let file = anonymous_file().unwrap();
    file.set_len(4096).unwrap();
    stilra_sys::memory::seal_size(&file).unwrap();
    let map = Arc::new(Mapping::new(&file, 4096).unwrap());
    let mut warm = WarmPools::default();
    warm.track(&map);
    assert_eq!(warm.memory_spans(), (4096, 0));
    assert_eq!(map.image(0, 4, 4, 1).unwrap(), &[0; 4]);
    assert_eq!(warm.memory_spans(), (4096, 4096));
    assert_eq!(warm.memory_spans(), (4096, 4096));
    assert!(map.recently_read());
    assert_eq!(Arc::strong_count(&map), 1);
    assert_eq!(warm.pools.len(), 1);
    assert!(!warm.armed);
}

#[test]
fn sweep_releases_tracking_capacity_after_a_burst() {
    let file = anonymous_file().unwrap();
    file.set_len(4096).unwrap();
    let mut warm = WarmPools::default();
    let pools: Vec<_> = (0..256)
        .map(|_| Arc::new(Mapping::new(&file, 4096).unwrap()))
        .collect();
    for pool in &pools {
        warm.track(pool);
    }
    assert_eq!(warm.pools.len(), pools.len());
    drop(pools);

    assert!(!warm.sweep());
    assert!(warm.pools.is_empty());
    assert!(warm.pools.capacity() <= TRACKED_RESERVE);
}

#[test]
fn small_pools_stay_resident_without_rearming_the_timer() {
    const LEN: usize = 127 * 4096;
    const {
        assert!(LEN < MIN_DISCARD_BYTES);
    }
    let file = anonymous_file().unwrap();
    file.set_len(LEN as u64).unwrap();
    std::fs::write(
        format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&file)),
        vec![3; LEN],
    )
    .unwrap();
    let map = Arc::new(Mapping::new(&file, LEN).unwrap());
    let mut warm = WarmPools::default();
    warm.track(&map);
    let mut copy = vec![0; LEN];
    assert!(map.copy_rows(0, LEN, &mut copy, LEN, LEN, 1));
    assert_eq!(resident_kib(LEN), LEN / 1024);
    assert!(
        !warm.sweep(),
        "small pool must not keep the sweep timer armed"
    );
    assert_eq!(resident_kib(LEN), LEN / 1024, "small pool stays resident");
}

#[test]
fn lazy_udmabuf_pool_stays_unmapped_in_warm_pools_until_cpu_read() {
    const LEN: usize = 769 * 4096;
    let file = Arc::new(anonymous_file().unwrap());
    file.set_len(LEN as u64).unwrap();
    std::fs::write(
        format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&*file)),
        vec![9; LEN],
    )
    .unwrap();

    let map = Arc::new(Mapping::lazy(file, LEN).unwrap());
    let mut warm = WarmPools::default();
    warm.track(&map);

    // Zero-copy udmabuf path never touches CPU mapping: 0 mapped bytes, no sweep.
    assert!(!map.is_mapped());
    assert_eq!(warm.memory_spans(), (0, 0));
    assert!(!warm.sweep());
    assert!(!map.is_mapped());

    // First CPU read maps lazily, becomes tracked by WarmPools, and evicts on quiet sweep.
    let mut copy = vec![0; LEN];
    assert!(map.copy_rows(0, LEN, &mut copy, LEN, LEN, 1));
    assert!(map.is_mapped());
    assert_eq!(warm.memory_spans(), (LEN, LEN));
    assert_eq!(resident_kib(LEN), LEN / 1024);
    assert!(warm.sweep(), "read in this period stays warm");
    assert!(!warm.sweep(), "quiet period evicts resident pages");
    assert_eq!(resident_kib(LEN), 0);
}
