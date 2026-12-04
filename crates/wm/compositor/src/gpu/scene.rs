use crate::{effects::Scene, state::State};
use std::io::Result;
use wm_core::layout::Rect;
use wm_sys::vk::{Area, Paint};

pub(super) fn area(r: Rect) -> Area {
    Area {
        x: r.x,
        y: r.y,
        width: r.w as u32,
        height: r.h as u32,
    }
}
pub(super) fn visible(r: Rect) -> bool {
    r.w > 0 && r.h > 0
}

pub(super) fn software(s: &State) -> bool {
    s.hdr_active
        || s.output_color.is_some()
        || s.banner.is_some()
        || s.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && (surface.hdr.is_some()
                    || surface.ten_bit
                    || surface.color.is_some()
                    || s.effects_enabled
                        && (surface.effects.blur != 0 || surface.effects.frost != 0))
        })
}

pub(super) fn paint(s: &State, frame: &mut Paint<'_>) -> Result<()> {
    let scene = Scene {
        surfaces: &s.surfaces,
        model: &s.model,
        bounds: s.bounds(),
        pixel_pool: None,
    };
    for damage in s.dirty.iter() {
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
                    let r = edge.clip(clip);
                    if visible(r) {
                        frame.fill(area(r), [red, green, blue, 1.0])?;
                    }
                }
            }
            let content = surface.content().clip(clip);
            if s.effects_enabled && surface.force_opaque && visible(content) {
                frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
            }
            let image = surface.buffer_rect();
            let scissor = image.clip(content);
            if visible(scissor) {
                let opacity = if s.effects_enabled {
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
