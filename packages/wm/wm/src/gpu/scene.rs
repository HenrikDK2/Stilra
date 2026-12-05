use crate::{effects::Scene, state::State};
use std::io::Result;
use stilra_sys::vk::{Area, Paint};
use wm_core::layout::Rect;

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

pub(super) fn software(state: &State) -> bool {
    state.hdr_active
        || state.capture.reads_frame()
        || state.output_color.is_some()
        || state.banner.is_some()
        || state.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && (surface.hdr.is_some()
                    || surface.ten_bit
                    || surface.color.is_some()
                    || state.effects_enabled
                        && (surface.effects.blur != 0 || surface.effects.frost != 0))
        })
}

pub(super) fn paint(state: &State, frame: &mut Paint<'_>) -> Result<()> {
    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        pixel_pool: None,
    };

    for damage in state.dirty.iter() {
        let damage = damage.clip(scene.bounds);

        if !visible(damage) {
            continue;
        }

        frame.fill(
            area(damage),
            [21.0 / 255.0, 24.0 / 255.0, 30.0 / 255.0, 1.0],
        )?;

        for surface in scene.ordered() {
            let Some(tile) = surface.rect else { continue };
            let clip = tile.clip(damage);

            if !visible(clip) {
                continue;
            }

            if surface.border {
                let rgb = if surface.active {
                    [68, 164, 218]
                } else {
                    [54, 62, 68]
                };
                let [red, green, blue] = rgb.map(|n| n as f32 / 255.0);

                for edge in crate::render::edges(tile) {
                    let rect = edge.clip(clip);

                    if visible(rect) {
                        frame.fill(area(rect), [red, green, blue, 1.0])?;
                    }
                }
            }

            let content = surface.content().clip(clip);

            if state.effects_enabled && surface.force_opaque && visible(content) {
                frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
            }

            let image = surface.buffer_rect();
            let scissor = image.clip(content);

            if visible(scissor) {
                let opacity = if state.effects_enabled {
                    f32::from(surface.effects.opacity) / 100.0
                } else {
                    1.0
                };
                frame.blit(surface.id, area(image), area(scissor), opacity)?;
            }
        }
    }

    Ok(())
}
