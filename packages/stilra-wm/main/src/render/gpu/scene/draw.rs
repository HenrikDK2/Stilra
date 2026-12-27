//! Draw an individual placed image and record its actual scissor and pass.
mod panel;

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
) -> Result<bool> {
    let mut drew = false;

    for (rect, color) in state.render.anim.session_shades(damage) {
        if visible(rect) {
            frame.fill(area(rect), premultiplied(color.to_u32().to_be_bytes()))?;
            drew = true;
        }
    }

    if show_banner && super::super::banner::Texture::shown(state).is_some() {
        super::super::banner::draw(state, frame, damage)?;
        drew = true;
    }

    if let Some(flash) = state
        .bell_flash_rect()
        .map(|rect| rect.clip(damage))
        .filter(|rect| visible(*rect))
    {
        frame.fill(
            area(flash),
            premultiplied(state.style.theme.bell_flash.to_u32().to_be_bytes()),
        )?;
        drew = true;
    }

    if state.veil_active() && !super::super::display::veil_after_capture(state) {
        for (shade, alpha) in state.veil_areas(damage) {
            frame.fill(area(shade), [0., 0., 0., f32::from(alpha) / 255.])?;
            drew = true;
        }
    }

    Ok(drew)
}

pub(super) struct Placed<'a> {
    pub surface: &'a Surface,
    pub place: &'a Placement,
}

pub(super) fn draw(
    state: &State,
    frame: &mut Paint<'_>,
    target: Placed<'_>,
    damage: Rect,
    backdrops: Option<&Backdrops>,
    focus: bool,
) -> Result<()> {
    let Placed { surface, place } = target;

    // Animated windows draw at their animated rectangle and opacity.
    if state.overlay_shows(surface.id) {
        return Ok(());
    }

    let clip = place.tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    let mut draw = stilra_trace::profile::span!("surface-scene", [surface.id.into(), 0, 0, 1]);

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

    if state.render.effects_enabled && surface.material.force_opaque && visible(content) {
        frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
    }

    let opacity = if state.render.effects_enabled {
        place.opacity * f32::from(surface.material.effects.opacity) / 100.0
            * (surface.hints.alpha_modifier.current() as f32 / u32::MAX as f32)
    } else {
        place.opacity
    };

    let fused = match backdrops {
        Some(backdrops) if effects::filtered(state.render.effects_enabled, surface) => {
            backdrop(frame, surface, place, clip, backdrops, opacity)?
        }
        _ => false,
    };

    let solid_pixel = solid_color(state, surface);
    if crate::render::pad::active(surface) {
        draw_padding(frame, surface, place, content, solid_pixel, opacity)?;
    }

    if let Some(color) = solid_pixel {
        solid(frame, place, clip, color, opacity)?;
        if let Some(span) = &mut draw
            && opacity != 0.
            && color != [0; 4]
        {
            record_draw(span, state, surface, place, clip, focus);
        }
    } else if !lazy::without_texture(surface) && !lazy::shadowless(surface) {
        if !fused {
            match surface.image.hdr.as_deref() {
                Some(image)
                    if focus
                        && image.output_path() == Some(crate::render::hdr_surface::Path::Over) =>
                {
                    // The native translucent image blends over the scene
                    // except where an SDR foreground also needs this pixel.
                    for &piece in &image.coverage.borrow().shadow {
                        blit(frame, surface.id, place, clip.clip(piece), opacity)?;
                    }
                }
                _ if focus && let Some(parts) = state.hdr.foregrounds.get(surface.id) => {
                    for &piece in &parts.native {
                        blit(frame, surface.id, place, clip.clip(piece), opacity)?;
                    }
                }
                _ => blit(frame, surface.id, place, clip, opacity)?,
            }
        }
        if let Some(span) = &mut draw {
            record_draw(span, state, surface, place, clip, focus);
        }
    }

    // On the main target (never a blur input) keep the SDR stack above
    // opaque HDR separate. The light pass blends it once over native light.
    if focus
        && let Some(image) = surface.image.hdr.as_deref()
        && matches!(
            image.output_path(),
            Some(crate::render::hdr_surface::Path::Direct | crate::render::hdr_surface::Path::Copy)
        )
    {
        let overlay = image.above.get().clip(content).clip(place.image);
        if visible(overlay) {
            frame.overwrite(area(overlay), [0.; 4])?;
        }
    }

    if place.outline.rounded() {
        border(frame, place.outline, clip, color)?;
    }

    if focus && color.is_some() {
        super::handle(frame, place, clip, surface)?;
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
    if surface.material.backdrop.smooth() && place.opacity < 1.0 {
        // Run the panel's blend pipeline on the transparent first frame,
        // before the presentation starts its clock. A cold pipeline can
        // otherwise stall for most of the fade on the first visible frame.
        if place.opacity <= 0.0 && !surface.is_panel() {
            return Ok(true);
        }
        let shown = place.image.clip(place.content).clip(clip);
        if visible(shown)
            && surface.image.solid_pixel.is_none()
            && !lazy::without_texture(surface)
            && let Some(blurred) = backdrops.get(&surface.id)
        {
            let client_opacity = if place.opacity > 0.0 {
                (opacity / place.opacity).min(1.0)
            } else {
                0.0
            };
            if surface.material.backdrop.full_window() {
                if let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
                {
                    draw.blend_piece(area(shown), place.opacity, client_opacity)?;
                    return Ok(true);
                }
                return Ok(false);
            }

            if !frame.can_frost(blurred, surface.id) {
                return Ok(false);
            }
            return panel::with_scratch(|scratch| {
                scratch.pieces.extend(effects::pieces(surface, shown));
                if scratch.pieces.is_empty() {
                    return Ok(false);
                }
                // Blit only the unfiltered parts so blurred pieces blend once.
                if !surface.material.blur.covers_at(place.image, shown) {
                    for &rect in scratch.partition(shown) {
                        frame.blit(surface.id, area(place.image), area(rect), opacity)?;
                    }
                }
                if let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
                {
                    for &rect in &scratch.pieces {
                        draw.blend_piece(area(rect), place.opacity, client_opacity)?;
                    }
                    return Ok(true);
                }
                Ok(false)
            });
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
        && surface.image.solid_pixel.is_none()
        && !lazy::without_texture(surface)
        && let Some(mut draw) = frame.frosted_client(blurred, surface.id, area(place.image))
    {
        // Preserve the unfiltered parts of rounded popovers, shadows and
        // gaps between dock segments. Fused draws replace only blur pieces.
        let shown = place.image.clip(place.content);
        let scissor = shown.clip(clip);
        if !surface.material.blur.covers_at(place.image, shown) && visible(scissor) {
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
    let mut color = surface.image.solid_pixel?;
    if state.render.effects_enabled && surface.material.force_opaque {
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
        || (place.image.w, place.image.h) != (surface.image.w, surface.image.h);
    let solid = solid_color(state, surface).map(|color| color[3]);
    let alpha = match solid {
        Some(255) => 2,
        Some(_) => 1,
        None if !surface.image.alpha => 0,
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
        | u64::from(surface.order.layer == -2) << 8
        | u64::from(!focus) << 9
        | u64::from(effects::filtered(state.render.effects_enabled, surface)) << 10;
    span.set_arg(1, pixels(area));
    span.set_arg(2, flags);
    span.set_arg(3, if solid.is_some() { 3 } else { 2 });
}

/// Only paint the exposed strips, never blend the client image twice.
fn draw_padding(
    frame: &mut Paint<'_>,
    surface: &Surface,
    place: &Placement,
    content: Rect,
    solid_pixel: Option<[u8; 4]>,
    opacity: f32,
) -> Result<()> {
    if visible(content) && visible(place.image) {
        for strip in content.subtract(place.image) {
            if let Some([b, g, r, a]) = solid_pixel {
                let rgba = [r, g, b, a].map(|value| f32::from(value) * opacity / 255.);
                frame.fill(area(strip), rgba)?;
            } else if !lazy::without_texture(surface) && !lazy::shadowless(surface) {
                frame.extend_edge(surface.id, area(place.image), area(strip), opacity)?;
            }
        }
    }

    Ok(())
}
