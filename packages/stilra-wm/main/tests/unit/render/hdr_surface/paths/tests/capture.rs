use super::*;
use wayland_server::protocol::wl_subsurface::WlSubsurface;
use wm_commit_model::subsurface::Subsurface;
use wm_core::damage::Damage;
use wm_hdr::visibility::HdrState;

fn attach_subsurface(display: &Display<State>, state: &mut State, child: usize, parent: usize) {
    let client = state.surfaces[child].obj.client().unwrap();
    let role = client
        .create_resource_from_objdata::<WlSubsurface, State>(
            &display.handle(),
            1,
            Arc::new(DummySession),
        )
        .unwrap();
    let parent_obj = state.surfaces[parent].obj.clone();
    let damage = Damage::new(state.w, state.h);
    state.surfaces[child].sub = Some(Box::new(Subsurface {
        role,
        parent: parent_obj,
        sync: false,
        offset: (0, 0),
        next_offset: None,
        place: None,
        place_dirty: false,
        cached: false,
        scale: Default::default(),
        opaque: None,
        input_region: Default::default(),
        buffer: Default::default(),
        lease: None,
        damage,
        callbacks: 0,
    }));
}

#[stilra_unit::test]
fn mark_captured_populates_visible_and_off_workspace_hdr_shadows_without_plan() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    plan(&mut state, None);
    {
        let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
        assert_eq!(hdr.output_path(), Some(Path::Direct));
        assert!(!hdr.shadow.get());
        assert!(hdr.stale);
        assert!(state.surfaces[1].image.pixels.iter().all(|&b| b == 0));
    }

    // Empty dirty: mark_captured must populate the visible HDR shadow synchronously.
    state.dirty.clear();
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    {
        let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
        assert!(state.surfaces[1].captured);
        assert!(hdr.shadow.get());
        assert!(!hdr.stale);
        assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
        assert!(state.hdr.active);
    }

    // Move off-workspace, stop capture, and simulate a fresh hidden commit leaving stale shadow.
    state.capture.streams.clear();
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    state.mark_captured();
    state.note_hdr_visibility();
    assert!(!state.hdr.active);

    wm_commit_pixels::hdr_import::begin(&mut state.surfaces[1]);
    state.surfaces[1]
        .image
        .pixels
        .as_chunks_mut::<4>()
        .0
        .fill([0xa0, 0xa0, 0xa0, 0xff]);
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(Rect::new(0, 0, 8, 8));
    wm_commit_pixels::hdr_import::import(&mut state, 1);
    state.surfaces[1].image.pixels.fill(0);
    state.note_hdr_visibility();
    assert!(!state.hdr.active);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);

    // Empty dirty: mark_captured on an off-workspace HDR window mirrors synchronously.
    state.dirty.clear();
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(state.surfaces[1].captured);
    assert!(hdr.shadow.get());
    assert!(!hdr.stale);
    assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
    assert!(state.hdr.active);
}

#[stilra_unit::test]
fn capture_commit_populates_newly_attached_hdr_subsurface_without_plan() {
    let (display, mut state, _client) = hdr_state();
    // Root toplevel (surface 0) is off-workspace and already captured.
    {
        let root = &mut state.surfaces[0];
        root.mapped = true;
        root.image.w = 16;
        root.image.h = 16;
        root.image.pixels = PixelStorage::new(16 * 16 * 4);
        root.rect = None;
        root.visual = None;
    }

    attach_preview_stream(&display, &mut state, 0, XRGB8888);
    state.surfaces[0].rect = None;
    state.surfaces[0].visual = None;
    assert!(state.surfaces[0].captured);

    // Surface 1 attaches as a new HDR subsurface and runs wm_commit_pixels::hdr_import::import before capture_commit.
    attach_subsurface(&display, &mut state, 1, 0);
    setup_hdr_surface(&mut state, 1, Rect::new(0, 0, 8, 8), false);
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    state.note_hdr_visibility();
    state.dirty.clear();
    {
        let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
        assert!(!state.surfaces[1].captured);
        assert!(!hdr.shadow.get());
        assert!(hdr.stale);
        assert!(state.surfaces[1].image.pixels.iter().all(|&b| b == 0));
    }

    state.capture_commit(1);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(state.surfaces[1].captured);
    assert!(hdr.shadow.get());
    assert!(!hdr.stale);
    assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
    assert!(state.hdr.active);
}

#[stilra_unit::test]
fn stopping_capture_on_off_workspace_hdr_surface_clears_shadow() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().shadow.get());

    // Stop capture while off-workspace: shadow flag clears immediately without plan().
    state.capture.streams.clear();
    state.mark_captured();
    assert!(!state.surfaces[1].captured);
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().shadow.get());

    // Subsequent hidden commit skips CPU mirror and marks stale instead.
    wm_commit_pixels::hdr_import::begin(&mut state.surfaces[1]);
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(rect);
    wm_commit_pixels::hdr_import::import(&mut state, 1);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);

    // prepare_shadows also clears any lingering shadow flag on uncaptured off-workspace HDR.
    state.surfaces[1]
        .image
        .hdr
        .as_ref()
        .unwrap()
        .shadow
        .set(true);
    state.hdr.active = true;
    state.dirty.add(rect);
    plan(&mut state, None);
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().shadow.get());
}

#[stilra_unit::test]
fn mark_captured_marks_gpu_hdr_shadow_without_cpu_mirror() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    {
        let hdr = state.surfaces[1].image.hdr.as_mut().unwrap();
        hdr.gpu = true;
        hdr.raw = PixelStorage::default();
        hdr.raw_rows.clear();
        hdr.shadow.set(false);
        hdr.stale = true;
    }

    state.dirty.clear();
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(hdr.shadow.get());
    assert!(hdr.stale);
    assert!(state.hdr.active);
}
