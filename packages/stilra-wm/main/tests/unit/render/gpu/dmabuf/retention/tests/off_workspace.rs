//! Off-workspace, animated, captured, overview, and 0-FPS idle eviction of DMA-BUF imports.
use super::*;
use wm_core::layout::Rect;
use wm_view_model::animation_path::Visual;
use wm_window_ops::overview::OverviewControlState as _;

#[stilra_unit::test]
fn off_workspace_current_dmabuf_evicts_while_keeping_wl_buffer_intact() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let current = buffer(&display, &state, 1);
    let swap_a = buffer(&display, &state, 1);
    let swap_b = buffer(&display, &state, 1);

    // Visible surface retains its current buffer while idle swapchain spares age out.
    state.surfaces[1].rect = Some(Rect::new(0, 0, 1920, 1080));
    state.surfaces[1].dma.current = Some(current.clone());

    let mut buffers = HashMap::from([
        (current.clone(), (Some(()), None)),
        (swap_a.clone(), (Some(()), None)),
        (swap_b.clone(), (Some(()), None)),
    ]);
    let mut retention = State::default();
    let t0 = 1_000_000_000_u64;
    retention.last_used.insert(current.clone(), (0, t0));
    retention.last_used.insert(swap_a.clone(), (0, t0));
    retention.last_used.insert(swap_b.clone(), (0, t0));

    // While visible, current stays pinned even past IDLE_NS; unused spares evict.
    purge_map(&mut buffers, &mut retention, &state, t0 + IDLE_NS, true);
    assert!(buffers.contains_key(&current));
    assert!(!buffers.contains_key(&swap_a));
    assert!(!buffers.contains_key(&swap_b));

    // Moving off-workspace releases the GPU import after IDLE_NS while preserving dma.current.
    state.surfaces[1].rect = None;
    let hidden_at = t0 + IDLE_NS;
    assert_eq!(
        next_expiry(&buffers, &retention, &state, hidden_at),
        Some(hidden_at + IDLE_NS)
    );

    // Zero-FPS idle purge (advance_tick = false) evicts at IDLE_NS without compose frames.
    let tick_before = retention.tick;
    purge_map(
        &mut buffers,
        &mut retention,
        &state,
        hidden_at + IDLE_NS - 1,
        false,
    );
    assert!(buffers.contains_key(&current));
    assert_eq!(retention.tick, tick_before);

    purge_map(
        &mut buffers,
        &mut retention,
        &state,
        hidden_at + IDLE_NS,
        false,
    );
    assert!(buffers.is_empty());
    assert_eq!(
        state.surfaces[1].dma.current.as_ref(),
        Some(&current),
        "WlBuffer stays attached on surface.dma.current for on-demand re-import"
    );
}

#[stilra_unit::test]
fn captured_animated_and_overview_surfaces_retain_current_dmabuf() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let buf = buffer(&display, &state, 1);
    state.surfaces[1].dma.current = Some(buf.clone());

    let mut buffers = HashMap::from([(buf.clone(), (Some(()), None))]);
    let mut retention = State::default();
    let t0 = 10_000_000_000_u64;
    retention.last_used.insert(buf.clone(), (0, t0));

    // Captured off-workspace surface stays held.
    state.surfaces[1].captured = true;
    purge_map(&mut buffers, &mut retention, &state, t0 + IDLE_NS, true);
    assert!(buffers.contains_key(&buf));
    state.surfaces[1].captured = false;

    // Animated (workspace slide / peek) surface stays held.
    let tile = Rect::new(0, 0, 100, 100);
    state.surfaces[1].visual = Some(Visual {
        base: tile,
        tile,
        opacity: 80,
        clip: None,
        stretch: false,
    });
    purge_map(&mut buffers, &mut retention, &state, t0 + 2 * IDLE_NS, true);
    assert!(buffers.contains_key(&buf));
    state.surfaces[1].visual = None;

    // Overview open keeps mapped surfaces' current imports held.
    let id = state.surfaces[1].id;
    state.model.insert_with_geometry(id, None, None);
    state.cycle_overview();
    state.surfaces[1].rect = None;
    assert!(state.render.anim.overview.visible());
    purge_map(&mut buffers, &mut retention, &state, t0 + 3 * IDLE_NS, true);
    assert!(buffers.contains_key(&buf));
}

#[stilra_unit::test]
fn pending_staged_and_queued_commits_stay_held_off_workspace() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let staged_buf = buffer(&display, &state, 0);
    let queued_buf = buffer(&display, &state, 1);

    state.surfaces[0].staged.buffer = Update::Set(staged_buf.clone());
    state.surfaces[1].staged.buffer = Update::Set(queued_buf.clone());
    state.surfaces[1].frames.timing.pending.at = Some(u64::MAX);
    assert!(state.defer_dma(1, None, None));

    let mut buffers = HashMap::from([
        (staged_buf.clone(), (Some(()), None)),
        (queued_buf.clone(), (Some(()), None)),
    ]);
    let mut retention = State::default();

    purge_map(&mut buffers, &mut retention, &state, IDLE_NS * 10, true);
    assert!(buffers.contains_key(&staged_buf));
    assert!(buffers.contains_key(&queued_buf));
}
