use super::effects::{self, Backdrops};
use crate::animation::Ghost;
use crate::render::animated::Placement;
use crate::state::{State, Surface};
use std::io::{Error, Result};
use stilra_sys::vk::{Area, Paint, Uploads};
use wm_core::layout::Rect;

pub(super) fn indicator(
    state: &State,
    pq: bool,
) -> impl Iterator<Item = (stilra_sys::vk::Area, [f32; 4])> {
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

const BACKGROUND: [f32; 4] = [21.0 / 255.0, 24.0 / 255.0, 30.0 / 255.0, 1.0];
/// Border color effects/sample.rs gives every window in a backdrop.
const INACTIVE_BORDER: [f32; 4] = [54.0 / 255.0, 62.0 / 255.0, 68.0 / 255.0, 1.0];
/// Stacking layers, bottom to top, as `Scene::ordered` walks them.
const LAYERS: std::ops::RangeInclusive<i8> = -2..=3;
/// High bit of a closing snapshot texture id; surface ids count up from 1.
const GHOST_TEXTURE: u32 = 1 << 31;

pub(super) fn area(rect: Rect) -> Area {
    Area {
        x: rect.x,
        y: rect.y,
        width: rect.w as u32,
        height: rect.h as u32,
    }
}

pub(super) fn visible(rect: Rect) -> bool {
    rect.w > 0 && rect.h > 0
}

/// Mixed HDR needs per-output conversion; capture may need the unveiled scene and underlays.
pub(super) fn software(state: &State) -> bool {
    state.mixed_hdr()
        || (state.capture.reads_frame()
            && (state.veil_active() || !state.capture.exclude.layout.restored.is_empty()))
        || state.banner.is_some()
}

pub(super) fn paint(state: &State, frame: &mut Paint<'_>, backdrops: &Backdrops) -> Result<()> {
    let scene = effects::scene(state);
    let highlight = state.tile_highlight();
    let split = highlight.is_some();

    for damage in state.dirty.iter() {
        let damage = damage.clip(scene.bounds);

        if !visible(damage) {
            continue;
        }

        frame.fill(area(damage), BACKGROUND)?;

        for layer in *LAYERS.start()..=*LAYERS.end() + i8::from(split) {
            if layer == 1
                && let Some(highlight) = highlight
            {
                crate::render::tile_preview::spans(
                    highlight,
                    state.scale,
                    damage,
                    |rect, rgba| {
                        let [red, green, blue, alpha] =
                            rgba.map(|channel| f32::from(channel) / 255.);
                        frame.fill(
                            area(rect),
                            [red * alpha, green * alpha, blue * alpha, alpha],
                        )
                    },
                )?;
            }

            for surface in scene.paint_stage(layer, split) {
                draw(state, frame, surface, damage, backdrops, true)?;
            }

            // Closing snapshots sit above the windows they leave behind.
            if layer == i8::from(split) {
                for ghost in &state.anim.ghosts {
                    draw_ghost(frame, ghost, damage)?;
                }
            }
        }

        if let Some(flash) = state
            .bell_flash_rect()
            .map(|rect| rect.clip(damage))
            .filter(|rect| visible(*rect))
        {
            let alpha = f32::from(crate::handlers::system_bell::ALPHA) / 255.0;
            frame.fill(area(flash), [alpha; 4])?;
        }

        if state.veil_active() {
            for (shade, alpha) in state.veil_areas(damage) {
                frame.fill(area(shade), [0., 0., 0., f32::from(alpha) / 255.])?;
            }
        }
    }

    Ok(())
}

/// Texture id of a closing snapshot, apart from every surface id.
pub(super) fn ghost_texture(id: u32) -> u32 {
    id | GHOST_TEXTURE
}

/// Whether texture `id` holds a closing snapshot still animating.
pub(super) fn ghost_shown(state: &State, id: u32) -> bool {
    state
        .anim
        .ghosts
        .iter()
        .any(|ghost| ghost_texture(ghost.id) == id)
}

/// Uploads each new closing snapshot once; its pixels never change.
pub(super) fn upload_ghosts(state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
    for ghost in &state.anim.ghosts {
        let picture = ghost.picture();

        if !picture.complete() || picture.solid.is_some() {
            continue;
        }

        let id = ghost_texture(ghost.id);
        let width = picture.width as u32;
        let height = picture.height as u32;

        if uploads.texture(id, width, height, picture.alpha)? {
            let bounds = Rect::new(0, 0, picture.width, picture.height);
            uploads.write(id, area(bounds), picture.pixels, picture.solid_rows)?;
        }
    }

    Ok(())
}

/// Draws closing snapshot `ghost` at its latest animated rectangle.
fn draw_ghost(frame: &mut Paint<'_>, ghost: &Ghost, damage: Rect) -> Result<()> {
    let Some(visual) = ghost.drawn else {
        return Ok(());
    };

    let picture = ghost.picture();
    let place = Placement::animated(&picture, visual);
    let clip = place.tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    border(frame, place.tile, clip, place.border, place.border_width)?;

    if !picture.complete() {
        return Ok(());
    }

    let opacity = place.opacity * (picture.multiplier as f32 / u32::MAX as f32);

    if let Some(color) = picture.solid {
        solid(frame, &place, clip, color, opacity)
    } else {
        blit(frame, ghost_texture(ghost.id), &place, clip, opacity)
    }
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
    frame.fill(area(source), BACKGROUND)?;

    let lower = effects::scene(state)
        .ordered()
        .take_while(|surface| surface.id != target.id);

    for surface in lower {
        draw(state, frame, surface, source, backdrops, false)?;
    }

    Ok(())
}

fn draw(
    state: &State,
    frame: &mut Paint<'_>,
    surface: &Surface,
    damage: Rect,
    backdrops: &Backdrops,
    focus: bool,
) -> Result<()> {
    // Animated windows draw at their animated rectangle and opacity.
    if state.overlay_shows(surface.id) {
        return Ok(());
    }

    let Some(place) = Placement::of(surface) else {
        return Ok(());
    };

    let clip = place.tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    // Backdrops show every border in the inactive color.
    let color = place
        .border
        .map(|color| if focus { color } else { INACTIVE_BORDER });

    border(frame, place.tile, clip, color, place.border_width)?;

    let content = place.content.clip(clip);

    if state.effects_enabled && surface.force_opaque && visible(content) {
        frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
    }

    if effects::filtered(state.effects_enabled, surface) {
        for rect in effects::pieces(surface, clip) {
            let blurred = backdrops
                .get(&surface.id)
                .ok_or_else(|| Error::other("backdrop not prepared"))?;
            frame.blurred(blurred, area(rect))?;
        }
    }

    let opacity = if state.effects_enabled {
        place.opacity * f32::from(surface.effects.opacity) / 100.0
            * (surface.alpha_modifier.current() as f32 / u32::MAX as f32)
    } else {
        place.opacity
    };

    if let Some(mut color) = surface.solid_pixel {
        if state.effects_enabled && surface.force_opaque {
            color[3] = 255;
        }

        solid(frame, &place, clip, color, opacity)
    } else {
        blit(frame, surface.id, &place, clip, opacity)
    }
}

#[inline(never)]
fn solid(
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

/// Fills the border strips of `tile` inside `clip` with `color`, if any.
fn border(
    frame: &mut Paint<'_>,
    tile: Rect,
    clip: Rect,
    color: Option<[f32; 4]>,
    width: i32,
) -> Result<()> {
    let Some(color) = color else {
        return Ok(());
    };

    for strip in crate::render::strips(tile, width) {
        let rect = strip.clip(clip);

        if visible(rect) {
            frame.fill(area(rect), color)?;
        }
    }

    Ok(())
}

/// Draws texture `texture` stretched over the placed image, clipped to its
/// content inside `clip`.
fn blit(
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
