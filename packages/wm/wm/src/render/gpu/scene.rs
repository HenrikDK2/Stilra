use super::effects::{self, Backdrops};
use super::ghost;
use crate::render::tile_preview::paint_zone;
use crate::render::{animated::Placement, visibility};
use crate::state::{State, Surface};
use std::io::{Error, Result};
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
    paint_rects(state, frame, backdrops, damage, true)
}

/// Paints every pixel of `region`, ignoring damage: offscreen layers start
/// undefined, so a layer that is sampled whole (blur) must be drawn whole.
pub(super) fn paint_whole(
    state: &State,
    frame: &mut Paint<'_>,
    backdrops: &Backdrops,
    region: Rect,
) -> Result<()> {
    paint_rects(state, frame, backdrops, std::iter::once(region), false)
}

use super::occlusion::{paint_area, pixels};

fn paint_rects(
    state: &State,
    frame: &mut Paint<'_>,
    backdrops: &Backdrops,
    damages: impl Iterator<Item = Rect>,
    report: bool,
) -> Result<()> {
    let scene = effects::scene(state);
    let background = background(scene.background);
    let preview = state.tile_preview_zone();
    let colors = state.tile_preview_colors();
    let split = preview.is_some();
    let layers = *LAYERS.start()..=*LAYERS.end() + i8::from(split);
    let mut stack: Vec<(i8, &Surface)> = Vec::new();

    for layer in layers.clone() {
        // A window leaving its workspace can still paint at its animated tile.
        stack.extend(
            scene
                .paint_stage(layer, split)
                .filter(|s| s.rect.is_some() || s.visual.is_some())
                .map(|s| (layer, s)),
        );
    }

    let mut visibility = super::occlusion::Visible::default();
    let (mut painted, mut dirty_px) = (0u64, 0u64);

    for damage in damages {
        if !visible(damage) {
            continue;
        }

        dirty_px += pixels(damage);
        visibility.compute(state, &stack, damage);
        if report {
            stilra_trace::profile::instant!("scene-cover", {
                let open: u64 = visibility.open.iter().copied().map(pixels).sum();
                [
                    pixels(damage),
                    pixels(damage).saturating_sub(open),
                    open,
                    state.seq.wrapping_add(1),
                ]
            });
        }

        // Start at the highest surface that supplies every damaged pixel.
        let first = visibility::top_cover(
            state,
            stack.iter().map(|(_, surface)| *surface),
            damage,
            state.render.effects_enabled,
            false,
        );
        let mut covered = first.is_some();
        let mut next = 0;

        for &piece in &visibility.open {
            painted += pixels(piece);
            frame.overwrite(area(piece), background)?;
        }

        for layer in layers.clone() {
            if layer == 1
                && !covered
                && let Some(rect) = preview
            {
                paint_zone::<std::io::Error>(rect, colors, damage, |piece, color| {
                    if visible(piece) {
                        frame.fill(area(piece), premultiplied(color))?;
                    }

                    Ok(())
                })?;
            }

            while let Some(&(at, surface)) = stack.get(next)
                && at == layer
            {
                let index = next;
                next += 1;

                if covered {
                    covered = first != Some(surface.id);

                    if covered {
                        continue;
                    }
                }

                let _paint_time = state.frame_log.time_surface(surface.id);

                for &piece in visibility.of(index) {
                    painted += surface.rect.map_or(0, |tile| pixels(tile.clip(piece)));
                    draw(state, frame, surface, piece, backdrops, true)?;
                }
            }

            // Closing snapshots sit above the windows they leave behind.
            if layer == i8::from(split) && !covered {
                for ghost in &state.render.anim.ghosts {
                    ghost::draw_ghost(frame, ghost, damage)?;
                }
            }
        }

        for (rect, color) in state.render.anim.session_shades(damage) {
            if visible(rect) {
                frame.fill(area(rect), premultiplied(color.to_u32().to_be_bytes()))?;
            }
        }

        super::banner::draw(state, frame, damage)?;

        if let Some(flash) = state
            .bell_flash_rect()
            .map(|rect| rect.clip(damage))
            .filter(|rect| visible(*rect))
        {
            frame.fill(
                area(flash),
                premultiplied(state.theme.bell_flash.to_u32().to_be_bytes()),
            )?;
        }

        if state.veil_active() && !super::display::veil_after_capture(state) {
            for (shade, alpha) in state.veil_areas(damage) {
                frame.fill(area(shade), [0., 0., 0., f32::from(alpha) / 255.])?;
            }
        }
    }

    if report {
        paint_area(state, painted, dirty_px);
    }

    Ok(())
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
        draw(state, frame, surface, source, backdrops, false)?;
    }

    Ok(())
}

pub(super) fn draw(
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

    let mut draw = stilra_trace::profile::span!("surface-scene", [surface.id.into(), 0, 0, 1]);

    if focus {
        frame.gpu_boundary("gpu-scene", 0);
    }

    // Backdrops show every border in the inactive color.
    let color = place.border.map(|color| {
        if focus {
            color
        } else {
            premultiplied(surface.outline_color(false))
        }
    });

    if !place.outline.rounded() {
        border(frame, place.outline, clip, color)?;
    }

    if focus && color.is_some() && surface.handle_color[3] != 0 {
        // The bar reaches a little above the tile, into the gap.
        let bar = place.outline.handle_rect().clip(damage);

        if visible(bar) {
            frame.fill(area(bar), premultiplied(surface.handle_color))?;
        }
    }

    let content = place.content.clip(clip);

    if state.render.effects_enabled && surface.force_opaque && visible(content) {
        frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
    }

    if effects::filtered(state.render.effects_enabled, surface) {
        for rect in effects::pieces(surface, clip) {
            let blurred = backdrops
                .get(&surface.id)
                .ok_or_else(|| Error::other("backdrop not prepared"))?;
            frame.blurred(blurred, area(rect))?;
        }
    }

    let opacity = if state.render.effects_enabled {
        place.opacity * f32::from(surface.effects.opacity) / 100.0
            * (surface.alpha_modifier.current() as f32 / u32::MAX as f32)
    } else {
        place.opacity
    };

    if let Some(mut color) = surface.solid_pixel {
        if state.render.effects_enabled && surface.force_opaque {
            color[3] = 255;
        }

        solid(frame, &place, clip, color, opacity)?;
        if let Some(span) = &mut draw
            && opacity != 0.
            && color != [0; 4]
        {
            record_draw(span, state, surface, &place, clip, focus, Some(color[3]));
        }
    } else if !super::lazy::without_texture(surface) {
        blit(frame, surface.id, &place, clip, opacity)?;
        if let Some(span) = &mut draw {
            record_draw(span, state, surface, &place, clip, focus, None);
        }
    }

    if place.outline.rounded() {
        border(frame, place.outline, clip, color)?;
    }

    if focus {
        frame.gpu_boundary("gpu-scene-surface", surface.id);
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

/// Only inspect declarations while recording. A moving or scaled image need not
/// sample the same local rectangle as the scissor, so leave its alpha unknown.
fn record_draw(
    span: &mut stilra_trace::profile::Span,
    state: &State,
    surface: &Surface,
    place: &Placement,
    clip: Rect,
    focus: bool,
    solid: Option<u8>,
) {
    let area = place.image.clip(place.content).clip(clip);
    if !visible(area) {
        return;
    }
    let animated = surface.visual.is_some();
    let scaled = surface.scaling.placement.is_some()
        || (place.image.w, place.image.h) != (surface.image_w, surface.image_h);
    let alpha = match solid {
        Some(255) => 2,
        Some(_) => 1,
        None if !surface.alpha => 0,
        None if !animated && !scaled && visibility::opaque_image(surface, area) => 3,
        None => 1,
    };
    let translucent = place.opacity < 1. || state.render.effects_enabled && !surface.full_opacity();
    let flags = alpha
        | u64::from(translucent) << 2
        | u64::from(place.outline.rounded()) << 3
        | u64::from(animated) << 4
        | u64::from(state.capture.exclude.hides(surface.id)) << 5
        | u64::from(scaled) << 6
        | u64::from(place.image.clip(place.content) != place.image) << 7
        | u64::from(surface.stack == -2) << 8
        | u64::from(!focus) << 9
        | u64::from(effects::filtered(state.render.effects_enabled, surface)) << 10;
    span.set_arg(1, pixels(area));
    span.set_arg(2, flags);
    span.set_arg(3, if solid.is_some() { 3 } else { 2 });
}
