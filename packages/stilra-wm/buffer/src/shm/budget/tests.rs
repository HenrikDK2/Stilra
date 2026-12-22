use super::*;

#[test]
fn pool_count_is_capped_per_client_and_released() {
    let budget = Arc::new(Budget::<u32>::default());
    let held: Vec<_> = (0..MAX_POOLS)
        .map(|_| budget.pool(&1, 1).unwrap())
        .collect();

    assert!(budget.pool(&1, 1).is_none());
    assert!(budget.pool(&2, 1).is_some());
    drop(held);
    assert!(budget.pool(&1, 1).is_some());
}

#[test]
fn mapped_bytes_are_capped_and_overflow_safe() {
    let budget = Arc::new(Budget::<u32>::default());
    let fd = budget.pool(&1, 1).unwrap();
    let map = fd.map(MAX_BYTES).unwrap();

    assert!(fd.map(1).is_none());
    assert!(fd.map(usize::MAX).is_none());
    drop(map);
    assert!(fd.map(1).is_some());
}

#[test]
fn buffers_keep_pool_and_mapping_charged_after_pool_destroy() {
    let budget = Arc::new(Budget::<u32>::default());
    let mut buffers = Vec::new();

    // CreatePool, CreateBuffer, destroy the pool: the fd and mapping stay held.
    for _ in 0..MAX_POOLS {
        let fd = budget.pool(&1, 1).expect("pool within cap");
        let map = fd.map(4096).unwrap();
        buffers.push(map.buffer().unwrap());
    }

    assert!(budget.pool(&1, 1).is_none(), "leaked pools went uncharged");
    buffers.pop();
    assert!(budget.pool(&1, 1).is_some());
}

#[test]
fn a_client_past_half_its_budget_is_not_roomy() {
    let budget = Arc::new(Budget::<u32>::default());
    let half = budget.pool(&1, 1).unwrap().map(MAX_BYTES / 2).unwrap();
    let buffer = half.buffer().unwrap();
    assert!(buffer.roomy());
    let more = budget.pool(&1, 1).unwrap().map(1).unwrap();
    assert!(!buffer.roomy());
    drop(more);
    assert!(buffer.roomy());
    let _pools: Vec<_> = (0..MAX_POOLS / 2)
        .map(|_| budget.pool(&1, 1).unwrap())
        .collect();
    assert!(!buffer.roomy());
}

#[test]
fn live_buffers_are_capped() {
    let budget = Arc::new(Budget::<u32>::default());
    let map = budget.pool(&1, 1).unwrap().map(4096).unwrap();
    let held: Vec<_> = (0..MAX_BUFFERS).map(|_| map.buffer().unwrap()).collect();

    assert!(map.buffer().is_none());
    drop(held);
    assert!(map.buffer().is_some());
}

#[test]
fn grown_pool_fits_once_the_old_mapping_is_released() {
    let budget = Arc::new(Budget::<u32>::default());
    let fd = budget.pool(&1, 1).unwrap();
    let mut map = Some(fd.map(600 << 20).unwrap());

    // Resize 600 MiB to 700 MiB: release the old mapping before charging the new.
    drop(map.take());
    map = fd.map(700 << 20);
    assert!(map.is_some());
}

#[test]
fn repeated_growth_is_not_capped_by_a_lifetime_count() {
    let budget = Arc::new(Budget::<u32>::default());
    let fd = budget.pool(&1, 1).unwrap();
    let mut map = fd.map(4096).unwrap();

    for step in 2..500 {
        drop(map);
        map = fd
            .map(4096 * step)
            .expect("incremental growth must keep working");
    }
}

#[test]
fn shared_clients_get_a_larger_quota() {
    let budget = Arc::new(Budget::<u32>::default());
    let fd = budget.pool(&1, SHARED_QUOTA).unwrap();

    assert!(fd.map(MAX_BYTES * SHARED_QUOTA).is_some());
    assert!(budget.pool(&2, 1).unwrap().map(MAX_BYTES + 1).is_none());
}
