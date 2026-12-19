mod draw;
use super::effects::{self, Backdrops};
use super::ghost;
use crate::render::animated::Placement;
use crate::render::tile_preview::paint_zone;
use crate::state::{State, Surface};
pub(super) use draw::draw;
use std::io::Result;
use stilra_sys_vulkan::vk::Paint;
use wm_core::layout::Rect;

pub(super) fn indicator(
    state: &State,
    pq: bool,
) -> impl Iterator<Item = (stilra_sys_vulkan::vk::Area, [f32; 4])> {
    state
        .capture
        .indicator
        .strips
        .iter()
        .map(move |strip| (area(strip.rect), strip.rgba(pq)))
}

/// Repaint persistent decorations before readback, even at unchanged geometry.
pub(super) fn erase_indicator(state: &mut State) {
    for strip in &state.capture.indicator.strips {
        state.dirty.add(strip.rect);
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
    paint_region(state, frame, backdrops, state.bounds())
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
            state.seq.wrapping_add(1),
        ]
    });
}

fn paint_preview(
    frame: &mut Paint<'_>,
    zone: crate::animation::Zone,
    colors: crate::render::tile_preview::Colors,
    damage: Rect,
) -> Result<()> {
    paint_zone::<std::io::Error>(zone, colors, damage, |piece, color| {
        if visible(piece) {
            frame.fill(area(piece), premultiplied(color))?;
        }
        Ok(())
    })
}

/// Reuses an empty `Vec`'s heap allocation for a different reference lifetime.
fn reuse_vec<T, U>(mut vec: Vec<T>) -> Vec<U> {
    vec.clear();
    vec.into_iter().map(|_| unreachable!()).collect()
}

type SceneScratch = (super::occlusion::Visible, Vec<(i8, &'static Surface)>);

thread_local! {
    static SCENE_SCRATCH: std::cell::Cell<SceneScratch> =
        std::cell::Cell::new(Default::default());
}

struct ScratchGuard<'s>(super::occlusion::Visible, Vec<(i8, &'s Surface)>);

impl Drop for ScratchGuard<'_> {
    fn drop(&mut self) {
        let vis = std::mem::take(&mut self.0);
        let stack = reuse_vec(std::mem::take(&mut self.1));
        SCENE_SCRATCH.with(|cell| cell.set((vis, stack)));
    }
}

fn paint_rects(
    state: &State,
    frame: &mut Paint<'_>,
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
                .filter(|s| s.rect.is_some() || s.visual.is_some())
                .filter(|s| exclude.is_none_or(|ex| ex.mode(s, &state.surfaces).is_none()))
                .map(|s| (layer, s)),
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
            frame.overwrite(area(piece), background)?;
        }

        for layer in layers.clone() {
            if layer == 1
                && !covered
                && let Some(rect) = preview
            {
                paint_preview(frame, rect, colors, damage)?;
            }

            while let Some(&(at, surface)) = stack.get(next)
                && at == layer
            {
                let index = next;
                next += 1;

                covered = false;
                let pieces = visibility.of(index);
                if pieces.is_empty() {
                    continue;
                }

                let _paint_time = state.frame_log.time_surface(surface.id);

                for &piece in pieces {
                    painted += surface.rect.map_or(0, |tile| pixels(tile.clip(piece)));
                    draw(state, frame, surface, piece, draw_backdrops, true)?;
                }
            }

            // Closing snapshots sit above the windows they leave behind.
            if layer == i8::from(split) && !covered && exclude.is_none() {
                for ghost in &state.render.anim.ghosts {
                    ghost::draw_ghost(frame, ghost, damage)?;
                }
            }
        }

        draw::paint_overlays(state, frame, damage, exclude.is_none())?;
    }

    if report {
        paint_area(state, painted, dirty_px);
    }

    Ok(())
}

/// A lone static wallpaper covering every sample replaces the desktop fill.
/// Anything else (including an output seam) needs the normal scene paint.
pub(super) fn opaque_wallpaper(state: &State, target: u32, source: Rect) -> Option<(u32, Rect)> {
    let mut walls = effects::scene(state)
        .ordered()
        .take_while(|s| s.id != target)
        .filter(|s| !state.overlay_shows(s.id))
        .filter_map(|s| Some((s, Placement::of(s)?)))
        .filter(|(_, place)| visible(place.tile.clip(source)));
    let (wall, place) = walls.next()?;
    if !wall.wallpaper_source()
        || walls.next().is_some()
        || wall.visual.is_some()
        || wall.alpha
        || !wall.full_opacity()
        || wall.solid_pixel.is_some()
        || wall.force_opaque
        || wall.dma.current.is_some()
        || super::lazy::without_texture(wall)
        || place.border.is_some()
        || place
            .tile
            .clip(place.content)
            .clip(place.image)
            .clip(source)
            != source
    {
        return None;
    }
    Some((wall.id, place.image))
}

/// Paints what lies below `target` inside `source` the way effects/sample.rs
/// samples it: borders in the inactive color, filtered surfaces over their
/// own backdrops.
pub(super) fn paint_below(
    state: &State,
    frame: &mut Paint<'_>,
    target: &Surface,
    source: Rect,
    backdrops: &Backdrops,
) -> Result<()> {
    let scene = effects::scene(state);
    frame.fill(area(source), background(scene.background))?;

    let lower = scene
        .ordered()
        .take_while(|surface| surface.id != target.id);

    for surface in lower {
        draw(state, frame, surface, source, Some(backdrops), false)?;
    }

    Ok(())
}

#[inline(never)]
pub(super) fn solid(
    frame: &mut Paint<'_>,
    place: &Placement,
    clip: Rect,
    [blue, green, red, alpha]: [u8; 4],
    opacity: f32,
) -> Result<()> {
    let scissor = place.image.clip(place.content).clip(clip);
    let color = [red, green, blue, alpha].map(|channel| f32::from(channel) * opacity / 255.0);

    if visible(scissor) && color != [0.0; 4] {
        frame.fill(area(scissor), color)?;
    }

    Ok(())
}

fn premultiplied([red, green, blue, alpha]: [u8; 4]) -> [f32; 4] {
    let alpha = f32::from(alpha) / 255.0;
    let [red, green, blue] = [red, green, blue].map(|channel| f32::from(channel) / 255.0 * alpha);

    [red, green, blue, alpha]
}

/// Fills the border strips of `tile` inside `clip` with `color`, if any.
pub(super) fn border(
    frame: &mut Paint<'_>,
    outline: crate::render::outline::Outline,
    clip: Rect,
    color: Option<[f32; 4]>,
) -> Result<()> {
    let Some(color) = color else {
        return Ok(());
    };

    outline.visit(clip, |rect| {
        if visible(rect) {
            frame.fill(area(rect), color)?;
        }

        Ok(())
    })
}

/// Draws texture `texture` stretched over the placed image, clipped to its
/// content inside `clip`.
pub(super) fn blit(
    frame: &mut Paint<'_>,
    texture: u32,
    place: &Placement,
    clip: Rect,
    opacity: f32,
) -> Result<()> {
    let scissor = place.image.clip(place.content).clip(clip);

    if visible(scissor) {
        frame.blit(texture, area(place.image), area(scissor), opacity)?;
    }

    Ok(())
}
