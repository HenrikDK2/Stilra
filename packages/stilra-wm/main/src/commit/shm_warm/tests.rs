use super::*;
use crate::{
    commit::{apply::ApplyStateOps as _, shm::ShmStateOps as _},
    user_data::Data,
};
use stilra_sys::memory::anonymous_file;
use wm_state::State;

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

#[stilra_unit::test]
fn quiet_pools_are_unmapped_one_sweep_after_their_last_read() {
    // An unusual size identifies this mapping in smaps.
    const LEN: usize = 773 * 4096;
    let file = anonymous_file().unwrap();
    file.set_len(LEN as u64).unwrap();
    std::fs::write(
        format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&file)),
        vec![7; LEN],
    )
    .unwrap();
    let map = Arc::new(Mapping::new(&file, LEN).unwrap());
    let mut warm = WarmPools::default();
    warm.track(&map);
    let mut copy = vec![0; LEN];
    let read = |copy: &mut [u8]| assert!(map.copy_rows(0, LEN, copy, LEN, LEN, 1));

    assert!(!warm.sweep(), "an unread pool needs no sweep");
    read(&mut copy);
    assert_eq!(resident_kib(LEN), LEN / 1024);
    assert!(warm.sweep(), "read in this period: warm, kept");
    assert_eq!(resident_kib(LEN), LEN / 1024);
    read(&mut copy);
    assert!(warm.sweep(), "read again: still kept");
    assert_eq!(resident_kib(LEN), LEN / 1024);
    assert!(
        !warm.sweep(),
        "a full quiet period: released, nothing left to sweep"
    );
    assert_eq!(resident_kib(LEN), 0);
    read(&mut copy);
    assert_eq!(
        copy[LEN - 1],
        7,
        "the pool stays readable after the release"
    );
    drop(map);
    warm.sweep();
    assert!(warm.pools.is_empty(), "dead pools leave the list");
}

#[stilra_unit::test]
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

#[stilra_unit::test]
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

#[stilra_unit::test]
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

#[stilra_unit::test]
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

#[stilra_unit::test]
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

#[stilra_unit::test]
fn idle_row_scratch_is_released_after_quiet_sweep_and_kept_while_active() {
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
    use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
    use wm_buffer::{shm::Buffer, staged::Update};
    use wm_core::layout::Rect;

    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let layer = client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(surface.obj.clone()))
        .unwrap();
    surface.layer_shell.role = Some(layer);

    let mut raw = Buffer::test_shm(&client, 64, 32);
    raw.alpha = true;
    let buffer = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, raw)
        .unwrap();
    surface.staged.buffer = Update::Set(buffer.clone());
    state.apply_commit(1);

    // Small alpha commit allocates and touches row_scratch without tracking a > 1 MiB pool.
    let initial_bytes = state.row_scratch_bytes();
    assert!(initial_bytes > 0);
    assert!(state.shm.row_scratch_used);

    // Drain any pool_read flag so settle_shm must arm purely from row_scratch_used.
    stilra_sys::memory::take_pool_read();
    state.settle_shm();
    assert!(
        state.shm.warm.armed,
        "settle_shm must arm sweep timer when row_scratch was used"
    );

    // First sweep: used during this period -> kept intact and asks for another sweep.
    assert!(state.sweep_quiet_shm());
    assert_eq!(state.row_scratch_bytes(), initial_bytes);

    // Another CPU row-diff commit during the next period keeps row_scratch intact.
    state.surfaces[1].staged.buffer = Update::Set(buffer.clone());
    state.surfaces[1].damage.add(Rect::new(0, 0, 64, 32));
    state.apply_commit(1);
    assert!(state.shm.row_scratch_used);
    assert!(state.sweep_quiet_shm());
    assert_eq!(state.row_scratch_bytes(), initial_bytes);

    // Full quiet period with no CPU row-diffing: row_scratch drops to 0 and timer stops.
    assert!(!state.sweep_quiet_shm());
    assert_eq!(state.row_scratch_bytes(), 0);
    assert!(state.shm.row_scratch.is_empty());

    // Subsequent CPU row-diff commit cleanly re-allocates and uses row_scratch.
    state.surfaces[1].staged.buffer = Update::Set(buffer);
    state.surfaces[1].damage.add(Rect::new(0, 0, 64, 32));
    state.apply_commit(1);
    assert!(state.row_scratch_bytes() > 0);
}

#[stilra_unit::test]
fn arm_pool_release_failure_clears_row_scratch_trigger() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    stilra_sys::memory::isolate_pool_reads();
    state.shm.row_scratch_used = true;

    state.finish_arm_pool_release(Err(std::io::Error::other("fd limit")));
    assert!(!state.shm.warm.armed);
    assert!(
        !state.shm.row_scratch_used,
        "failed timer arming must consume row_scratch_used so settle_shm does not spam warnings"
    );

    state.settle_shm();
    assert!(!state.shm.warm.armed);
}

#[stilra_unit::test]
fn shm_rows_read_arms_warm_pools_and_evicts_within_tightened_period() {
    use wm_buffer::shm::rows;
    use wm_core::layout::Rect;

    // Distinct page-aligned size (> MIN_DISCARD_BYTES) to locate this mapping in /proc/self/smaps.
    const W: i32 = 512;
    const H: i32 = 518;
    const LEN: usize = W as usize * H as usize * 4;

    assert_eq!(
        PERIOD_NS, 1_000_000_000,
        "quiet SHM pools should evict in 1–2 s"
    );
    const {
        assert!(LEN >= MIN_DISCARD_BYTES && LEN.is_multiple_of(4096));
    }

    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let file = anonymous_file().unwrap();
    file.set_len(LEN as u64).unwrap();
    std::fs::write(
        format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&file)),
        vec![5; LEN],
    )
    .unwrap();
    let map = Arc::new(Mapping::new(&file, LEN).unwrap());
    state.shm.warm.track(&map);

    // Forget earlier reads, then read exclusively through rows::diff_with_abort.
    stilra_sys::memory::isolate_pool_reads();
    let diff = rows::diff_with_abort(rows::DiffParams {
        map: &map,
        source: 0,
        stride: W as usize * 4,
        rect: Rect::new(0, 0, W, H),
        previous: &[],
        previous_arc: None,
        epoch: 0,
        allow_abort: false,
    });
    assert!(diff.is_some());
    assert_eq!(resident_kib(LEN), LEN / 1024);

    // settle_shm must observe the read from diff_with_abort and arm WarmPools.
    state.settle_shm();
    assert!(
        state.shm.warm.armed,
        "rows::diff_with_abort read must arm WarmPools via settle_shm"
    );

    // First sweep marks the mapping warm; second quiet sweep discards PTEs to 0 KiB.
    assert!(state.sweep_quiet_shm());
    assert_eq!(resident_kib(LEN), LEN / 1024);
    assert!(!state.sweep_quiet_shm());
    assert_eq!(resident_kib(LEN), 0);
}
