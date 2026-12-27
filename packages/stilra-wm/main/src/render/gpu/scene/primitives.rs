//! Low-level scene drawing primitives: solid fills, borders, blits, and focus handles.
use super::{area, visible};
use crate::render::{animated::Placement, outline::Outline};
use crate::state::Surface;
use std::io::Result;
use stilra_sys_vulkan::vk::Paint;
use wm_core::layout::Rect;

#[inline(never)]
pub(in super::super) fn solid(
    frame: &mut Paint<'_>,
    place: &Placement,
    clip: Rect,
    [blue, green, red, alpha]: [u8; 4],
    opacity: f32,
) -> Result<()> {
    let scissor = place.image.clip(place.content).clip(clip);
    let color = [red, green, blue, alpha].map(|channel| f32::from(channel) * opacity / 255.0);

    if visible(scissor) && color != [0.0; 4] {
        frame.fill_sdr(area(scissor), color)?;
    }

    Ok(())
}

pub(super) fn premultiplied([red, green, blue, alpha]: [u8; 4]) -> [f32; 4] {
    let alpha = f32::from(alpha) / 255.0;
    let [red, green, blue] = [red, green, blue].map(|channel| f32::from(channel) / 255.0 * alpha);

    [red, green, blue, alpha]
}

/// Fills the border strips of `tile` inside `clip` with `color`, if any.
pub(in super::super) fn border(
    frame: &mut Paint<'_>,
    outline: Outline,
    clip: Rect,
    color: Option<[f32; 4]>,
) -> Result<()> {
    let Some(color) = color else {
        return Ok(());
    };

    outline.visit(clip, |rect| {
        if visible(rect) {
            frame.fill_sdr(area(rect), color)?;
        }

        Ok(())
    })
}

/// Draws texture `texture` stretched over the placed image, clipped to its
/// content inside `clip`.
pub(in super::super) fn blit(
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

/// The focus handle overlays the client image without reserving any space.
pub(super) fn handle(
    frame: &mut Paint<'_>,
    place: &Placement,
    clip: Rect,
    surface: &Surface,
) -> Result<()> {
    let color = surface.decoration.indicator.handle_color;
    let bar = place.outline.handle_rect().clip(clip);
    if color[3] != 0 && visible(bar) {
        frame.fill_sdr(area(bar), premultiplied(color))?;
    }

    Ok(())
}
