//! Draw an individual placed image and record its actual scissor and pass.
use super::super::lazy;
use super::effects::Backdrops;
use super::{area, blit, border, effects, pixels, premultiplied, solid, visible};
use crate::render::{animated::Placement, visibility};
use crate::state::{State, Surface};
use std::io::{Error, Result};
use stilra_sys_vulkan::vk::Paint;
use wm_core::layout::Rect;

pub(super) fn paint_overlays(
    state: &State,
    frame: &mut Paint<'_>,
    damage: Rect,
    show_banner: bool,
) -> Result<()> {
    for (rect, color) in state.render.anim.session_shades(damage) {
        if visible(rect) {
            frame.fill(area(rect), premultiplied(color.to_u32().to_be_bytes()))?;
        }
    }

    if show_banner {
        super::super::banner::draw(state, frame, damage)?;
    }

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

    if state.veil_active() && !super::super::display::veil_after_capture(state) {
        for (shade, alpha) in state.veil_areas(damage) {
            frame.fill(area(shade), [0., 0., 0., f32::from(alpha) / 255.])?;
        }
    }

    Ok(())
}

pub(in super::super) fn draw(
    state: &State,
    frame: &mut Paint<'_>,
    surface: &Surface,
    damage: Rect,
    backdrops: Option<&Backdrops>,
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

    let content = place.content.clip(clip);

    if state.render.effects_enabled && surface.force_opaque && visible(content) {
        frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
    }

    let opacity = if state.render.effects_enabled {
        place.opacity * f32::from(surface.effects.opacity) / 100.0
            * (surface.alpha_modifier.current() as f32 / u32::MAX as f32)
    } else {
        place.opacity
    };

    let fused = match backdrops {
        Some(backdrops) if effects::filtered(state.render.effects_enabled, surface) => {
            backdrop(frame, surface, &place, clip, backdrops, opacity)?
        }
        _ => false,
    };

    if let Some(color) = solid_color(state, surface) {
        solid(frame, &place, clip, color, opacity)?;
        if let Some(span) = &mut draw
            && opacity != 0.
            && color != [0; 4]
        {
            record_draw(span, state, surface, &place, clip, focus);
        }
    } else if !lazy::without_texture(surface) && !lazy::shadowless(surface) {
        if !fused {
            blit(frame, surface.id, &place, clip, opacity)?;
        }
        if let Some(span) = &mut draw {
            record_draw(span, state, surface, &place, clip, focus);
        }
    }

    if place.outline.rounded() {
        border(frame, place.outline, clip, color)?;
    }

    // Draw the handle over the client image, without reserving any space.
    if focus && color.is_some() && surface.handle_color[3] != 0 {
        let bar = place.outline.handle_rect().clip(clip);

        if visible(bar) {
            frame.fill(area(bar), premultiplied(surface.handle_color))?;
        }
    }

    if focus {
        frame.gpu_boundary("gpu-scene-surface", surface.id);
    }

    Ok(())
}

/// Returns whether the backdrop pass also painted the client.
fn backdrop(
    frame: &mut Paint<'_>,
    surface: &Surface,
    place: &Placement,
    clip: Rect,
    backdrops: &Backdrops,
    opacity: f32,
) -> Result<bool> {
    // A smooth or full-window live backdrop is part of the fading surface.
    // A separate opaque reconstruction would erase the scene below it.
    if surface.backdrop.smooth() && place.opacity < 1.0 {
        if place.opacity <= 0.0 {
            return Ok(true);
        }
        let shown = place.image.clip(place.content).clip(clip);
        if visible(shown)
            && surface.solid_pixel.is_none()
            && !lazy::without_texture(surface)
            && let Some(blurred) = backdrops.get(&surface.id)
        {
            let client_opacity = (opacity / place.opacity).min(1.0);
            if surface.backdrop.full_window() {
                if let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
                {
                    draw.blend_piece(area(shown), place.opacity, client_opacity)?;
                    return Ok(true);
                }
                return Ok(false);
            }

            let blur_pieces: Vec<Rect> = effects::pieces(surface, shown).collect();
            if blur_pieces.is_empty() {
                return Ok(false);
            }
            if frame.can_frost(blurred, surface.id) {
                // Blit only the unfiltered parts (rounded edges, shadows, gaps)
                // so blurred pieces blend once over the live scene.
                if !surface.blur.covers_at(place.image, shown) {
                    for rect in subtract_rects(shown, &blur_pieces) {
                        frame.blit(surface.id, area(place.image), area(rect), opacity)?;
                    }
                }
                if let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
                {
                    for rect in blur_pieces {
                        draw.blend_piece(area(rect), place.opacity, client_opacity)?;
                    }
                    return Ok(true);
                }
            }
        }
        return Ok(false);
    }
    let mut pieces = effects::pieces(surface, clip).peekable();
    if pieces.peek().is_none() {
        return Ok(false);
    }
    let blurred = backdrops
        .get(&surface.id)
        .ok_or_else(|| Error::other("backdrop not prepared"))?;
    if opacity == 1.0
        && surface.visual.is_none()
        && surface.solid_pixel.is_none()
        && !lazy::without_texture(surface)
        && let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
    {
        // Preserve the unfiltered parts of rounded popovers, shadows and
        // gaps between dock segments. Fused draws replace only blur pieces.
        let shown = place.image.clip(place.content);
        let scissor = shown.clip(clip);
        if !surface.blur.covers_at(place.image, shown) && visible(scissor) {
            draw.blit_client(area(scissor))?;
        }
        for rect in pieces {
            draw.replace_piece(area(rect))?;
        }
        return Ok(true);
    }

    for rect in pieces {
        frame.blurred(blurred, area(rect))?;
    }
    Ok(false)
}

fn solid_color(state: &State, surface: &Surface) -> Option<[u8; 4]> {
    let mut color = surface.solid_pixel?;
    if state.render.effects_enabled && surface.force_opaque {
        color[3] = 255;
    }
    Some(color)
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
) {
    let area = place.image.clip(place.content).clip(clip);
    if !visible(area) {
        return;
    }
    let animated = surface.visual.is_some();
    let scaled = surface.scaling.placement.is_some()
        || (place.image.w, place.image.h) != (surface.image_w, surface.image_h);
    let solid = solid_color(state, surface).map(|color| color[3]);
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

/// Pieces of `base` not covered by any rectangle in `cutouts`.
fn subtract_rects(base: Rect, cutouts: &[Rect]) -> Vec<Rect> {
    let mut parts = vec![base];
    for &cut in cutouts {
        let mut next = Vec::with_capacity(parts.len());
        for rect in parts {
            let overlap = rect.clip(cut);
            if !visible(overlap) {
                next.push(rect);
                continue;
            }
            if overlap.y > rect.y {
                next.push(Rect::new(rect.x, rect.y, rect.w, overlap.y - rect.y));
            }
            let overlap_bottom = overlap.y + overlap.h;
            let rect_bottom = rect.y + rect.h;
            if overlap_bottom < rect_bottom {
                next.push(Rect::new(
                    rect.x,
                    overlap_bottom,
                    rect.w,
                    rect_bottom - overlap_bottom,
                ));
            }
            if overlap.x > rect.x {
                next.push(Rect::new(rect.x, overlap.y, overlap.x - rect.x, overlap.h));
            }
            let overlap_right = overlap.x + overlap.w;
            let rect_right = rect.x + rect.w;
            if overlap_right < rect_right {
                next.push(Rect::new(
                    overlap_right,
                    overlap.y,
                    rect_right - overlap_right,
                    overlap.h,
                ));
            }
        }
        parts = next;
        if parts.is_empty() {
            break;
        }
    }
    parts
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn subtract_rects_partitions_unfiltered_panel_edges_without_overlap() {
    let panel = Rect::new(0, 0, 72, 200);
    let pills = [Rect::new(8, 12, 56, 60), Rect::new(8, 100, 56, 80)];
    let strips = subtract_rects(panel, &pills);
    let area = |r: Rect| i64::from(r.w) * i64::from(r.h);
    let remaining: i64 = strips.iter().copied().map(area).sum();
    let covered: i64 = pills.iter().copied().map(area).sum();
    assert_eq!(remaining + covered, area(panel));
    for strip in &strips {
        for pill in &pills {
            assert!(!visible(strip.clip(*pill)));
        }
    }
    assert!(subtract_rects(panel, &[panel]).is_empty());
}
