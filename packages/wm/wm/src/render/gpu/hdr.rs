//! HDR output stage of the Vulkan renderer: native HDR surface images and the
//! conversion of each frame into output PQ, matching render/output_color.rs
//! and render/hdr_surface.
//!
//! The SDR scene composes into the canvas as it does without HDR, with
//! fallback-path HDR surfaces drawn from their tone-mapped SDR shadow. On an
//! HDR output the light pass then converts the damaged frame into output
//! light and draws "direct", "over" and "copy" surfaces from their native
//! images over it, and the encode pass writes PQ codes.
use super::coalesce;
use super::scene::{area, visible};
use crate::profile::surfaces;
use crate::render::Damage;
use crate::render::hdr_surface::Image;
use crate::state::{State, Surface};
use std::collections::HashMap;
use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_color::Transform;
use stilra_sys::shaders::Color;
use stilra_sys::vk::{Format, Paint, Uploads};
use wm_core::layout::Rect;

/// Bit of a native-image texture id; below the closing-snapshot bit.
const NATIVE_TEXTURE: u32 = 1 << 30;

/// `src_tf` flag of the COLOR shader: source alpha reads as one.
pub(super) const OPAQUE: u32 = 1 << 8;

/// Native image paths seen by the previous frame, by surface id.
#[derive(Default)]
pub(super) struct NativeImages {
    paths: HashMap<u32, &'static str>,
}

impl NativeImages {
    /// Forgets surfaces whose id `keep` rejects.
    pub(super) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.paths.retain(|id, _| keep(*id));
    }

    /// Uploads the native image of `surface` while it paints in output space.
    /// Returns true when its SDR texture must be rewritten in full: a path
    /// change replaced or blanked the SDR shadow without surface damage.
    pub(super) fn upload(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
    ) -> Result<bool> {
        let path = surface.hdr.as_deref().and_then(Image::output_path);

        let changed = match path {
            Some(path) => self.paths.insert(surface.id, path) != Some(path),
            None => self.paths.remove(&surface.id).is_some(),
        };

        let Some(image) = surface.hdr.as_deref().filter(|_| path.is_some()) else {
            return Ok(changed);
        };

        let (raw, rows, _) = image.native();
        let (width, height) = (surface.image_w as u32, surface.image_h as u32);

        if raw.len() != width as usize * height as usize * 4 {
            return Ok(changed);
        }

        let id = native_texture(surface.id);

        let format = if surface.ten_bit {
            Format::AR30
        } else {
            Format::AR24
        };

        // The shader, not the view, decides whether alpha counts (`opaque`).
        let fresh = uploads.texture_as(id, width, height, true, format)?;
        let bounds = Rect::new(0, 0, surface.image_w, surface.image_h);

        if fresh || changed {
            let mut upload = surfaces::upload_rects(surface.id, &[bounds], bounds);
            uploads.gpu_upload_boundary(0);
            uploads.write(id, area(bounds), raw, rows)?;
            surfaces::upload_routes(&mut upload, uploads, surface.id);
            uploads.gpu_upload_boundary(surface.id);
        } else if let Some(damage) = damage {
            coalesce::coalesce(
                damage.iter().map(|r| r.clip(bounds)),
                coalesce::UPLOAD,
                merged,
            );

            if !merged.is_empty() {
                let mut upload = surfaces::upload_rects(surface.id, merged, bounds);
                uploads.gpu_upload_boundary(0);

                for &rect in merged.iter().filter(|rect| visible(**rect)) {
                    uploads.write(id, area(rect), raw, rows)?;
                }

                surfaces::upload_routes(&mut upload, uploads, surface.id);

                uploads.gpu_upload_boundary(surface.id);
            }
        }

        Ok(changed)
    }
}

/// Whether texture `id` is a native image of a surface still painting in output space.
pub(super) fn native_shown(state: &State, id: u32) -> bool {
    id & NATIVE_TEXTURE != 0
        && state.surfaces.iter().any(|surface| {
            native_texture(surface.id) == id
                && surface.mapped
                && surface
                    .hdr
                    .as_deref()
                    .and_then(Image::output_path)
                    .is_some()
        })
}

fn native_texture(id: u32) -> u32 {
    id | NATIVE_TEXTURE
}

/// Push constants for `transform`; an `opaque` source ignores its alpha channel.
pub(super) fn shader(transform: &Transform, opaque: bool) -> Color {
    let params = transform.shader();

    Color {
        rows: params.rows,
        src: params.src,
        dst: params.dst,
        src_y: params.src_y,
        src_tf: params.src_tf | if opaque { OPAQUE } else { 0 },
        dst_y: params.dst_y,
        dst_tf: params.dst_tf,
        tone: params.tone,
    }
}

/// Submits the painted SDR frame; on an HDR output first converts every
/// damaged rect into output light and PQ codes.
pub(super) fn submit(state: &State, paint: Paint<'_>) -> Result<OwnedFd> {
    let Some(output) = &state.output_color else {
        return paint.submit_with_overlay(super::scene::indicator(state, false));
    };

    let mut light = paint.light()?;
    let frame = shader(&output.frame_transform(), true);
    let scene = super::effects::scene(state);

    for damage in state.dirty.iter() {
        let damage = damage.clip(scene.bounds);

        if !visible(damage) {
            continue;
        }

        light.frame(area(damage), &frame)?;

        // Bottom to top, so translucent images blend over lower ones once.
        for surface in scene.ordered() {
            if state.overlay_shows(surface.id) {
                continue;
            }

            let Some(image) = surface.hdr.as_deref() else {
                continue;
            };

            let Some(path) = image.output_path().filter(|_| surface.rect.is_some()) else {
                continue;
            };

            let buffer = surface.buffer_rect();
            let clip = buffer.clip(surface.content()).clip(damage);

            if !visible(clip) {
                continue;
            }

            let (_, _, source) = image.native();
            // "direct" and "copy" images are opaque; "over" blends by coverage.
            let transform = output.surface_transform(source, path == "copy");
            let transform = shader(&transform, path != "over");
            let texture = native_texture(surface.id);
            light.texture(texture, area(buffer), area(clip), &transform)?;
        }

        super::cursor::draw(&mut light, state, damage, &frame)?;
    }

    let icc = output.icc_grid().map(|_| {
        let mut params = frame;
        params.dst[1] = output.icc_peak();
        params
    });

    light.submit(
        state
            .dirty
            .iter()
            .map(|damage| damage.clip(scene.bounds))
            .filter(|damage| visible(*damage))
            .map(area),
        icc.as_ref().map(|params| (super::color::LUT, params)),
        super::scene::indicator(state, true),
    )
}
