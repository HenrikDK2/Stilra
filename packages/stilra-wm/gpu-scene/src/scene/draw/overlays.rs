//! Session overlays (shades, notice banner, bell flash, veil) and resize padding strips.
use super::super::super::lazy;
use std::io::Result;
use stilra_sys_vulkan_canvas::Paint;
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_gpu::visible;
use wm_gpu_paint::primitives::premultiplied;
use wm_links::contracts::SessionSystemBellState as _;
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_state::State;
use wm_state::Surface;
use wm_state::picture::Placement;

pub fn paint_overlays(
    state: &State,
    frame: &mut Paint<'_>,
    damage: Rect,
    show_banner: bool,
) -> Result<bool> {
    let mut drew = false;

    for (rect, color) in state.render.anim.session_shades(damage) {
        if visible(rect) {
            frame.fill_sdr(area(rect), premultiplied(color.to_u32().to_be_bytes()))?;
            drew = true;
        }
    }

    if show_banner && wm_gpu_paint::banner::shown(state).is_some() {
        wm_gpu_paint::banner::draw(state, frame, damage)?;
        drew = true;
    }

    if let Some(flash) = state
        .bell_flash_rect()
        .map(|rect| rect.clip(damage))
        .filter(|rect| visible(*rect))
    {
        frame.fill_sdr(
            area(flash),
            premultiplied(state.style.theme.bell_flash.to_u32().to_be_bytes()),
        )?;
        drew = true;
    }

    if state.veil_active() && !wm_gpu_paint::display::veil_after_capture(state) {
        for (shade, alpha) in state.veil_areas(damage) {
            frame.fill_sdr(area(shade), [0., 0., 0., f32::from(alpha) / 255.])?;
            drew = true;
        }
    }

    Ok(drew)
}

/// Only paint the exposed strips, never blend the client image twice.
pub fn draw_padding(
    frame: &mut Paint<'_>,
    surface: &Surface,
    place: &Placement,
    content: Rect,
    solid_pixel: Option<[u8; 4]>,
    opacity: f32,
) -> Result<()> {
    let unmirrored_hdr = frame.hdr_scene_params().is_some()
        && super::super::super::hdr_scene::is_hdr_surface(surface)
        && surface
            .image
            .hdr
            .as_deref()
            .is_some_and(|image| !image.shadow.get());
    if visible(content) && visible(place.image) {
        for strip in content.subtract(place.image) {
            if let Some([b, g, r, a]) = solid_pixel {
                let rgba = [r, g, b, a].map(|value| f32::from(value) * opacity / 255.);
                frame.fill_sdr(area(strip), rgba)?;
            } else if !lazy::without_texture(surface)
                && !lazy::shadowless(surface)
                && !unmirrored_hdr
            {
                frame.extend_edge(surface.id, area(place.image), area(strip), opacity)?;
            }
        }
    }

    Ok(())
}
