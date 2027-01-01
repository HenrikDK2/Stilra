use crate::render::hdr_surface::shown::HdrShownState;
use crate::render::{
    animation::preview::AnimationPreviewState as _, tile_preview::TilePreviewState as _,
    views::frame::ViewsFrameState as _,
};
mod backdrop;
pub(super) use backdrop::{opaque_wallpaper, paint_below};
mod draw;
mod primitives;
use super::{
    effects::{self, Backdrops},
    ghost,
};
use crate::{
    capture::ApplyExclusions as _,
    render::{animated::Placement, tile_preview::paint_zone},
    state::{State, Surface},
};
pub(super) use primitives::{blit, border, solid};
use primitives::{handle, premultiplied};
use std::io::Result;
use stilra_sys_vulkan::vk::Paint;
use wm_core::layout::Rect;

pub(super) fn draw(
    state: &State,
    frame: &mut Paint<'_>,
    surface: &Surface,
    damage: Rect,
    backdrops: Option<&Backdrops>,
    focus: bool,
) -> Result<()> {
    let Some(place) = Placement::of(surface) else {
        return Ok(());
    };

    draw::draw(
        state,
        frame,
        draw::Placed {
            surface,
            place: &place,
        },
        damage,
        backdrops,
        focus,
    )
}

/// The share indicator on the monitor this frame is for.
pub(super) fn indicator(
    state: &State,
    pq: bool,
) -> impl Iterator<Item = (stilra_sys_vulkan::vk::Area, [f32; 4])> {
    let shown = state.drawn_area();
    let strips = state.capture.indicator.strips.iter();

    strips
        .map(move |strip| (strip.rect.clip(shown), strip.rgba(pq)))
        .filter(|(rect, _)| visible(*rect))
        .map(|(rect, color)| (area(rect), color))
}

/// Repaint persistent decorations before readback, even at unchanged geometry. The part on
/// another monitor is repainted with the frames of that one.
pub(super) fn erase_indicator(state: &mut State) {
    let shown = state.drawn_area();

    for strip in &state.capture.indicator.strips {
        state.dirty.add(strip.rect.clip(shown));
    }
}

/// Stacking layers, bottom to top, as `Scene::ordered` walks them.
const LAYERS: std::ops::RangeInclusive<i8> = -2..=3;

pub(super) fn background(pixel: [u8; 4]) -> [f32; 4] {
    let [blue, green, red, _] = pixel.map(|channel| f32::from(channel) / 255.0);
    [red, green, blue, 1.0]
}

pub(super) use wm_gpu::{area, visible};

pub(super) fn paint(state: &State, frame: &mut Paint<'_>, backdrops: &Backdrops) -> Result<()> {
    paint_region(state, frame, backdrops, state.drawn_area())
}

pub(super) fn paint_region(
    state: &State,
    frame: &mut Paint<'_>,
    backdrops: &Backdrops,
    region: Rect,
) -> Result<()> {
    let damage = state.dirty.iter().map(|damage| damage.clip(region));
    paint_rects(state, frame, backdrops, damage, true, None)
}

/// Paints every pixel of `region`, ignoring damage: offscreen layers start
/// undefined, so a layer that is sampled whole (blur) must be drawn whole.
pub(super) fn paint_whole(
    state: &State,
    frame: &mut Paint<'_>,
    backdrops: &Backdrops,
    region: Rect,
) -> Result<()> {
    paint_rects(
        state,
        frame,
        backdrops,
        std::iter::once(region),
        false,
        None,
    )
}

/// Like [`paint_whole`], omitting surfaces matching `exclude` (plus ghosts and banner)
/// for capture-redacted offscreen layers.
pub(super) fn paint_whole_excluding(
    state: &State,
    frame: &mut Paint<'_>,
    backdrops: &Backdrops,
    region: Rect,
    exclude: &crate::capture::exclude::Exclusions,
) -> Result<()> {
    paint_rects(
        state,
        frame,
        backdrops,
        std::iter::once(region),
        false,
        Some(exclude),
    )
}

use super::occlusion::{paint_area, pixels};

fn record_cover(state: &State, damage: Rect, uncovered: &[Rect]) {
    stilra_trace::profile::instant!("scene-cover", {
        let open: u64 = uncovered.iter().copied().map(pixels).sum();
        let total = pixels(damage);
        [
            total,
            total.saturating_sub(open),
            open,
            state.clock.seq.wrapping_add(1),
        ]
    });
}

trait SceneSink {
    fn background(&mut self, piece: Rect, color: [f32; 4]) -> Result<()>;
    fn preview(
        &mut self,
        zone: crate::animation::Zone,
        colors: crate::render::tile_preview::Colors,
        damage: Rect,
    ) -> Result<()>;
    fn surface(
        &mut self,
        state: &State,
        target: draw::Placed<'_>,
        piece: Rect,
        backdrops: Option<&Backdrops>,
    ) -> Result<()>;
    fn ghost(&mut self, ghost: &crate::animation::Ghost, damage: Rect) -> Result<()>;
    fn overlays(&mut self, state: &State, damage: Rect, show_banner: bool) -> Result<bool>;
    fn gpu_boundary(&mut self, stage: &'static str, surface: u32);
}

impl SceneSink for Paint<'_> {
    fn background(&mut self, piece: Rect, color: [f32; 4]) -> Result<()> {
        let color = match self.hdr_scene_params() {
            Some(params) => params.sdr_rgba_to_hdr(color),
            None => color,
        };
        self.overwrite(area(piece), color)
    }

    fn preview(
        &mut self,
        zone: crate::animation::Zone,
        colors: crate::render::tile_preview::Colors,
        damage: Rect,
    ) -> Result<()> {
        paint_zone::<std::io::Error>(zone, colors, damage, |piece, color| {
            if visible(piece) {
                self.fill_sdr(area(piece), premultiplied(color))?;
            }
            Ok(())
        })
    }

    fn surface(
        &mut self,
        state: &State,
        target: draw::Placed<'_>,
        piece: Rect,
        backdrops: Option<&Backdrops>,
    ) -> Result<()> {
        draw::draw(state, self, target, piece, backdrops, true)
    }

    fn ghost(&mut self, ghost: &crate::animation::Ghost, damage: Rect) -> Result<()> {
        ghost::draw_ghost(self, ghost, damage)
    }

    fn overlays(&mut self, state: &State, damage: Rect, show_banner: bool) -> Result<bool> {
        draw::paint_overlays(state, self, damage, show_banner)
    }

    fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        Paint::gpu_boundary(self, stage, surface);
    }
}

/// Reuses an empty `Vec`'s heap allocation for a different reference lifetime.
use crate::render::animated::reuse_vec;

type SceneScratch = (
    super::occlusion::Visible,
    Vec<(i8, &'static Surface, Placement)>,
);

thread_local! {
    static SCENE_SCRATCH: std::cell::Cell<SceneScratch> =
        std::cell::Cell::new(Default::default());
}

struct ScratchGuard<'s>(super::occlusion::Visible, Vec<(i8, &'s Surface, Placement)>);

impl Drop for ScratchGuard<'_> {
    fn drop(&mut self) {
        let vis = std::mem::take(&mut self.0);
        let stack = reuse_vec(std::mem::take(&mut self.1));
        SCENE_SCRATCH.with(|cell| cell.set((vis, stack)));
    }
}

fn paint_rects(
    state: &State,
    frame: &mut impl SceneSink,
    backdrops: &Backdrops,
    damages: impl Iterator<Item = Rect>,
    report: bool,
    exclude: Option<&crate::capture::exclude::Exclusions>,
) -> Result<()> {
    let (vis, stack) = SCENE_SCRATCH.with(|cell| cell.take());
    let mut guard = ScratchGuard(vis, reuse_vec(stack));
    let (visibility, stack) = (&mut guard.0, &mut guard.1);
    let scene = effects::scene(state);
    let background = background(scene.background);
    let preview = state.tile_preview_zone();
    let colors = state.tile_preview_colors();
    let split = preview.is_some();
    let layers = *LAYERS.start()..=*LAYERS.end() + i8::from(split);

    for layer in layers.clone() {
        // A window leaving its workspace can still paint at its animated tile.
        stack.extend(
            scene
                .paint_stage(layer, split)
                .filter(|s| exclude.is_none_or(|ex| ex.mode(s, &state.surfaces).is_none()))
                .filter_map(|s| Some((layer, s, Placement::of(s)?))),
        );
    }

    let empty_backdrops = Backdrops::new();
    let occlusion_backdrops = if exclude.is_some() {
        &empty_backdrops
    } else {
        backdrops
    };
    let draw_backdrops = exclude.is_none().then_some(backdrops);
    let (mut painted, mut dirty_px) = (0u64, 0u64);
    // Pre-surface GPU work (underlays, overview preparation, layout transitions,
    // render-pass entry) closes into "gpu-scene" before the first drawn surface.
    let mut scene_non_surface_work = true;

    for damage in damages {
        if !visible(damage) {
            continue;
        }

        dirty_px += pixels(damage);
        visibility.compute(state, stack, damage, occlusion_backdrops);
        if report {
            record_cover(state, damage, &visibility.open);
        }

        // A stack can fully cover the damage even when no individual surface
        // does. Below that point the preview and ghosts cannot show.
        let mut covered = visibility.first.is_some();
        let mut next = visibility.first.unwrap_or(0);

        for &piece in &visibility.open {
            painted += pixels(piece);
            frame.background(piece, background)?;
            scene_non_surface_work = true;
        }

        for layer in layers.clone() {
            if layer == 1
                && !covered
                && let Some(rect) = preview
            {
                frame.preview(rect, colors, damage)?;
                scene_non_surface_work = true;
            }

            while let Some(&(at, surface, place)) = stack.get(next)
                && at == layer
            {
                let index = next;
                next += 1;

                covered = false;
                let pieces = visibility.of(index);
                if pieces.is_empty() || state.overlay_shows(surface.id) {
                    continue;
                }

                let _paint_time = state.diagnostics.frames.time_surface(surface.id);

                if report && scene_non_surface_work {
                    frame.gpu_boundary("gpu-scene", 0);
                    scene_non_surface_work = false;
                }

                for &piece in pieces {
                    painted += surface.rect.map_or(0, |tile| pixels(tile.clip(piece)));
                    let target = draw::Placed {
                        surface,
                        place: &place,
                    };
                    frame.surface(state, target, piece, draw_backdrops)?;
                }

                if report {
                    frame.gpu_boundary("gpu-scene-surface", surface.id);
                }
            }

            // Closing snapshots sit above the windows they leave behind.
            if layer == i8::from(split) && !covered && exclude.is_none() {
                for ghost in &state.render.anim.ghosts {
                    frame.ghost(ghost, damage)?;
                    scene_non_surface_work = true;
                }
            }
        }

        if frame.overlays(state, damage, exclude.is_none())? {
            scene_non_surface_work = true;
        }
    }

    if report {
        paint_area(state, painted, dirty_px);
    }

    Ok(())
}

#[cfg(feature = "unit-tests")]
mod tests;
