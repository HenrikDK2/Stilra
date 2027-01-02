use crate::tests::ApplyStateOps as _;
use std::sync::Arc;
use stilra_sys::memory::Mapping;
use stilra_sys::memory::anonymous_file;
use wm_commit_model::warm::{MIN_DISCARD_BYTES, WarmPools};
use wm_commit_pixels::shm::ShmStateOps as _;
use wm_commit_shm::shm_warm::{PERIOD_NS, ShmWarmStateLocal as _, ShmWarmStateOps as _};
use wm_state::State;
use wm_testbed::SurfaceData;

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

#[test]
fn idle_row_scratch_is_released_after_quiet_sweep_and_kept_while_active() {
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
    use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
    use wm_buffer::{shm::Buffer, staged::Update};
    use wm_core_api::layout::Rect;

    let (display, mut state, _client) = wm_testbed::cursor_state();
    let handle = display.handle();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let layer = client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, SurfaceData)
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

#[test]
fn arm_pool_release_failure_clears_row_scratch_trigger() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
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

#[test]
fn shm_rows_read_arms_warm_pools_and_evicts_within_tightened_period() {
    use wm_buffer::shm::rows;
    use wm_core_api::layout::Rect;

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

    let (_display, mut state, _client) = wm_testbed::cursor_state();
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
        spare: &mut Default::default(),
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
