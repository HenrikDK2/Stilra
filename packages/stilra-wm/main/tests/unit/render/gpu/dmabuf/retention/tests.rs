use std::collections::HashMap;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Display, Resource};
use wm::testing::internals::commit::dmabuf::fence::DmabufFenceStateOps as _;
use wm_buffer::{shm::Buffer, staged::Update};
use wm_gpu_frame::dmabuf::retention::*;
use wm_gpu_model::dmabuf::Imports;
use wm_state::{ImportsDestroy, State as WmState};
use wm_surface_proto::dmabuf_fence::DmabufFenceSurfaceOps as _;

fn buffer(display: &Display<WmState>, state: &WmState, index: usize) -> WlBuffer {
    let client = state.surfaces[index].obj.client().unwrap();
    client
        .create_resource::<WlBuffer, _, WmState>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 8, 4),
        )
        .unwrap()
}

fn destroy(display: &Display<WmState>, imports: &mut Imports, buffer: &WlBuffer) {
    display
        .handle()
        .backend_handle()
        .destroy_object::<WmState>(&buffer.id())
        .unwrap();
    // The cache policy is independent of buffer format and successful Vulkan import.
    imports.destroyed(buffer);
}

#[stilra_unit::test]
fn unused_dead_imports_are_released_without_composition() {
    let (display, state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    imports.purge(&state, 0);
    assert_eq!(
        imports.buffers.len(),
        1,
        "a live swapchain entry is reusable"
    );
    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.retention.destroyed.is_empty());
}

#[stilra_unit::test]
fn destroyed_current_and_pending_attachments_outlive_protocol_objects() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    state.surfaces[1].dma.current = Some(buffer.clone());
    state.surfaces[0].staged.buffer = Update::Set(buffer.clone());
    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state, 0);
    assert_eq!(imports.buffers.len(), 1);
    assert_eq!(imports.retention.destroyed.len(), 1);

    state.surfaces[1].dma.current = None;
    imports.reap_destroyed(&state.surfaces);
    assert_eq!(
        imports.buffers.len(),
        1,
        "another surface still has a pending attachment"
    );
    state.surfaces[0].staged.buffer = Update::Preserve;
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.retention.destroyed.is_empty());
}

#[stilra_unit::test]
fn a_destroyed_queued_attachment_keeps_its_accepted_import_until_retired() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    state.surfaces[1].staged.buffer = Update::Set(buffer.clone());
    state.surfaces[1].frames.timing.pending.at = Some(u64::MAX);
    assert!(state.defer_dma(1, None, None));
    assert!(state.surfaces[1].staged.buffer.is_preserved());
    assert_eq!(state.surfaces[1].dma.queue_len(), 1);

    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state, 0);
    assert_eq!(imports.buffers.len(), 1);
    let surface = &mut state.surfaces[1];
    surface.retire_dma(&mut state.sync.release, &mut state.trace);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
}

#[stilra_unit::test]
fn idle_unheld_live_imports_evict_after_idle_frames() {
    let (display, state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let buf = buffer(&display, &state, 1);
    let mut buffers = HashMap::from([(buf.clone(), (Some(()), None))]);
    let mut retention = State::default();

    for _ in 1..IDLE_FRAMES {
        purge_map(&mut buffers, &mut retention, &state, 0, true);
        assert!(
            buffers.contains_key(&buf),
            "must survive before IDLE_FRAMES"
        );
    }

    purge_map(&mut buffers, &mut retention, &state, 0, true);
    assert!(
        buffers.is_empty(),
        "idle unheld import must evict at IDLE_FRAMES"
    );
    assert!(retention.last_used.is_empty());
}

#[stilra_unit::test]
fn lru_cap_evicts_oldest_unheld_imports_without_counting_failed_sentinels() {
    let (display, state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut buffers = HashMap::new();
    let mut retention = State::default();
    let mut imported = Vec::new();

    for step in 0..(MAX_UNHELD_IMPORTS + 4) {
        let buf = buffer(&display, &state, 1);
        retention.last_used.insert(buf.clone(), (step as u64, 0));
        buffers.insert(buf.clone(), (Some(()), None));
        imported.push(buf);
    }

    retention.tick = (MAX_UNHELD_IMPORTS + 4) as u64;

    // Failed-import sentinels must not consume the GPU texture cap.
    let failed = buffer(&display, &state, 1);
    retention
        .last_used
        .insert(failed.clone(), (retention.tick, 0));
    buffers.insert(failed.clone(), (None, None));

    purge_map(&mut buffers, &mut retention, &state, 0, true);

    assert!(buffers.contains_key(&failed));

    for evicted in &imported[..4] {
        assert!(
            !buffers.contains_key(evicted),
            "oldest unheld import must evict"
        );
    }

    for kept in &imported[4..] {
        assert!(
            buffers.contains_key(kept),
            "newest MAX_UNHELD_IMPORTS must stay"
        );
    }

    assert_eq!(buffers.len(), MAX_UNHELD_IMPORTS + 1);
}

#[stilra_unit::test]
fn held_imports_are_immune_to_idle_age_and_lru_eviction() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let held_buf = buffer(&display, &state, 1);
    state.surfaces[1].rect = Some(wm_core::layout::Rect::new(0, 0, 8, 4));
    state.surfaces[1].dma.current = Some(held_buf.clone());

    let mut buffers = HashMap::from([(held_buf.clone(), (Some(()), None))]);
    let mut retention = State::default();

    for step in 0..(IDLE_FRAMES + 5) {
        purge_map(&mut buffers, &mut retention, &state, step * IDLE_NS, true);
    }

    assert!(
        buffers.contains_key(&held_buf),
        "held import must survive idle ticks"
    );

    let now = (IDLE_FRAMES + 5) * IDLE_NS;
    // Flood with > MAX_UNHELD_IMPORTS newer unheld imports; held entry stays immune.
    for _ in 0..(MAX_UNHELD_IMPORTS + 3) {
        let buf = buffer(&display, &state, 1);
        retention
            .last_used
            .insert(buf.clone(), (retention.tick, now));
        buffers.insert(buf, (Some(()), None));
    }

    purge_map(&mut buffers, &mut retention, &state, now, true);
    assert!(
        buffers.contains_key(&held_buf),
        "held import must survive LRU cap"
    );
    assert_eq!(buffers.len(), MAX_UNHELD_IMPORTS + 1);
}

pub(crate) mod off_workspace;
pub(crate) mod subsurface;
