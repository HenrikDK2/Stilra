use std::io::Result;
use wm_anim::preview::AnimationPreviewState as _;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_gpu_scene::effects::Backdrops;
use wm_gpu_scene::scene::sink::SceneSink;
use wm_gpu_scene::scene::*;
use wm_state::{State, Surface};
use wm_window_ops::lifecycle::LifecycleState as _;

#[derive(Default)]
struct BoundaryRecorder {
    boundaries: Vec<(&'static str, u32)>,
    overlays_drew: bool,
    background_fills: usize,
    previews: usize,
    ghosts: usize,
    surface_pieces: Vec<u32>,
}

impl SceneSink for BoundaryRecorder {
    fn background(&mut self, _piece: Rect, _color: [f32; 4]) -> Result<()> {
        self.background_fills += 1;
        Ok(())
    }

    fn preview(
        &mut self,
        _zone: wm_anim::preview::Zone,
        _colors: wm_anim::tile_preview::Colors,
        _damage: Rect,
    ) -> Result<()> {
        self.previews += 1;
        Ok(())
    }

    fn surface(
        &mut self,
        _state: &State,
        target: draw::Placed<'_>,
        _piece: Rect,
        _backdrops: Option<&Backdrops>,
    ) -> Result<()> {
        self.surface_pieces.push(target.surface.id);
        Ok(())
    }

    fn ghost(&mut self, _ghost: &wm_state::anim::ghost::Ghost, _damage: Rect) -> Result<()> {
        self.ghosts += 1;
        Ok(())
    }

    fn overlays(&mut self, _state: &State, _damage: Rect, _show_banner: bool) -> Result<bool> {
        Ok(self.overlays_drew)
    }

    fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        self.boundaries.push((stage, surface));
    }
}

fn place_opaque(surface: &mut Surface, rect: Rect, layer: i8) {
    surface.mapped = true;
    surface.rect = Some(rect);
    surface.image.w = rect.w;
    surface.image.h = rect.h;
    surface.image.alpha = false;
    surface.image.solid_pixel = Some([0, 0, 0, 255]);
    surface.decoration.border = false;
    surface.order.layer = layer;
}

#[stilra_unit::test]
fn full_coverage_emits_initial_gpu_scene_once_and_skips_redundant_boundaries() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let damage = Rect::new(0, 0, 96, 48);
    // Surface 0 spans the full damage; surface 1 splits it into two visible pieces
    // while together leaving visibility.open empty.
    place_opaque(&mut state.surfaces[0], damage, 0);
    place_opaque(&mut state.surfaces[1], Rect::new(32, 0, 32, 48), 0);
    let [s0, s1] = [state.surfaces[0].id, state.surfaces[1].id];

    let mut recorder = BoundaryRecorder::default();
    paint_rects(
        &state,
        &mut recorder,
        &Backdrops::new(),
        std::iter::once(damage),
        true,
        None,
    )
    .unwrap();

    assert_eq!(
        recorder.background_fills, 0,
        "visibility.open must be empty"
    );
    assert_eq!(
        recorder.surface_pieces,
        [s0, s0, s1],
        "split surface must draw both pieces inside one gpu-scene-surface interval"
    );
    assert_eq!(
        recorder.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene-surface", s1),
        ]
    );
}

#[stilra_unit::test]
fn open_background_and_overlays_rearm_gpu_scene_before_next_surface() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let left = Rect::new(0, 0, 48, 48);
    let right_surface = Rect::new(48, 0, 24, 48);
    let right_with_open = Rect::new(48, 0, 48, 48);
    place_opaque(&mut state.surfaces[0], left, 0);
    place_opaque(&mut state.surfaces[1], right_surface, 0);
    let [s0, s1] = [state.surfaces[0].id, state.surfaces[1].id];

    // Fully covered second damage rect without non-surface work: no extra gpu-scene.
    let mut back_to_back = BoundaryRecorder::default();
    paint_rects(
        &state,
        &mut back_to_back,
        &Backdrops::new(),
        [left, right_surface].into_iter(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(back_to_back.background_fills, 0);
    assert_eq!(
        back_to_back.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene-surface", s1),
        ]
    );

    // Open background piece in the second damage rect re-arms gpu-scene before s1.
    let mut with_open = BoundaryRecorder::default();
    paint_rects(
        &state,
        &mut with_open,
        &Backdrops::new(),
        [left, right_with_open].into_iter(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(with_open.background_fills, 1);
    assert_eq!(
        with_open.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene", 0),
            ("gpu-scene-surface", s1),
        ]
    );

    // Overlay work at the end of the first damage rect re-arms gpu-scene before s1.
    let mut with_overlay = BoundaryRecorder {
        overlays_drew: true,
        ..Default::default()
    };
    paint_rects(
        &state,
        &mut with_overlay,
        &Backdrops::new(),
        [left, right_surface].into_iter(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(
        with_overlay.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene", 0),
            ("gpu-scene-surface", s1),
        ]
    );
}

#[stilra_unit::test]
fn preview_and_ghost_rearm_gpu_scene_before_next_surface() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let damage = Rect::new(0, 0, 96, 48);
    place_opaque(&mut state.surfaces[0], Rect::new(0, 0, 48, 48), 0);
    place_opaque(&mut state.surfaces[1], Rect::new(48, 0, 48, 48), 1);
    let [s0, s1] = [state.surfaces[0].id, state.surfaces[1].id];

    // Tile preview draws between layer 0 (s0) and top layer (s1).
    let drop_target = state
        .model
        .tile_drop_at(0, 10, None)
        .expect("default workspace must offer a tile drop zone");
    state.show_tile_preview(Some(drop_target));
    assert!(state.tile_preview_zone().is_some());

    let mut preview_rec = BoundaryRecorder::default();
    paint_rects(
        &state,
        &mut preview_rec,
        &Backdrops::new(),
        std::iter::once(damage),
        true,
        None,
    )
    .unwrap();
    assert_eq!(preview_rec.background_fills, 0);
    assert_eq!(preview_rec.previews, 1);
    assert_eq!(
        preview_rec.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene", 0),
            ("gpu-scene-surface", s1),
        ]
    );

    // Clear preview and add a closing ghost at layer 0 between s0 and s1.
    state.show_tile_preview(None);
    assert!(state.tile_preview_zone().is_none());
    state.render.anim.configure(wm_core::config::Animations {
        enabled: true,
        ..Default::default()
    });
    let ghost_source = &mut state.surfaces[1];
    ghost_source.x.window = Some(77);
    ghost_source.order.layer = 0;
    ghost_source.image.solid_pixel = None;
    ghost_source.image.pixels = PixelStorage::new(48 * 48 * 4);
    assert!(state.unmap_surface(1));
    assert_eq!(state.render.anim.ghosts.len(), 1);
    state.surfaces[1].x.window = None;
    place_opaque(&mut state.surfaces[1], Rect::new(48, 0, 48, 48), 1);

    let mut ghost_rec = BoundaryRecorder::default();
    paint_rects(
        &state,
        &mut ghost_rec,
        &Backdrops::new(),
        std::iter::once(damage),
        true,
        None,
    )
    .unwrap();
    assert_eq!(ghost_rec.background_fills, 0);
    assert_eq!(ghost_rec.ghosts, 1);
    assert_eq!(
        ghost_rec.boundaries,
        [
            ("gpu-scene", 0),
            ("gpu-scene-surface", s0),
            ("gpu-scene", 0),
            ("gpu-scene-surface", s1),
        ]
    );
}

#[stilra_unit::test]
fn offscreen_paint_with_report_false_emits_no_gpu_boundaries() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let damage = Rect::new(0, 0, 96, 48);
    place_opaque(&mut state.surfaces[0], Rect::new(0, 0, 32, 48), 0);
    place_opaque(&mut state.surfaces[1], Rect::new(32, 0, 32, 48), 1);

    let drop_target = state
        .model
        .tile_drop_at(0, 10, None)
        .expect("default workspace must offer a tile drop zone");
    state.show_tile_preview(Some(drop_target));

    let mut recorder = BoundaryRecorder {
        overlays_drew: true,
        ..Default::default()
    };
    paint_rects(
        &state,
        &mut recorder,
        &Backdrops::new(),
        std::iter::once(damage),
        false,
        None,
    )
    .unwrap();

    assert_eq!(recorder.background_fills, 1);
    assert_eq!(recorder.previews, 1);
    assert_eq!(
        recorder.surface_pieces,
        [state.surfaces[0].id, state.surfaces[1].id]
    );
    assert!(
        recorder.boundaries.is_empty(),
        "report == false must not emit any gpu_boundary timestamps"
    );
}
