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
use crate::render::hdr_surface::Path;
use crate::state::{State, Surface};
use std::io::Result;
use stilra_color::Transform;
use stilra_sys_vulkan::shaders::{Color, OPAQUE};
use stilra_sys_vulkan::vk::{Format, Uploads};
use wm_core::layout::Rect;

/// Bit of a native-image texture id; below the closing-snapshot bit.
const NATIVE_TEXTURE: u32 = 1 << 30;

pub(super) use wm_gpu_model::native::NativeImages;

/// Uploads of the native images.
pub(super) trait NativeUpload {
    /// Uploads the native image of `surface` while it paints in output space, or
    /// while unified HDR overview renders off-workspace thumbnails natively.
    fn upload_for(
        &mut self,
        state: &State,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
    ) -> Result<bool>;
    /// Uploads the native image of `surface` while it paints in output space.
    /// Returns true when its SDR texture must be rewritten in full: a path
    /// change replaced or blanked the SDR shadow without surface damage.
    #[cfg(feature = "unit-tests")]
    fn upload(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
    ) -> Result<bool>;
    fn upload_inner(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
        overview_native: bool,
    ) -> Result<bool>;
}

impl NativeUpload for NativeImages {
    fn upload_for(
        &mut self,
        state: &State,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
    ) -> Result<bool> {
        let overview_native =
            state.render.anim.overview.visible() && super::hdr_scene::supports_unified_hdr(state);
        self.upload_inner(uploads, surface, damage, merged, overview_native)
    }

    #[cfg(feature = "unit-tests")]
    fn upload(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
    ) -> Result<bool> {
        self.upload_inner(uploads, surface, damage, merged, false)
    }

    fn upload_inner(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        damage: Option<&Damage>,
        merged: &mut Vec<Rect>,
        overview_native: bool,
    ) -> Result<bool> {
        let path = surface.image.hdr.as_deref().and_then(|image| {
            image
                .output_path()
                .or_else(|| {
                    (overview_native && crate::render::hdr_surface::hdr_content(image.native().2))
                        .then_some(Path::Direct)
                })
                .map(|path| (path, image.shadow.get()))
        });

        let previous = match path {
            Some(path) => self.paths.insert(surface.id, path),
            None => self.paths.remove(&surface.id),
        };
        let changed = previous != path;

        let Some(image) = surface.image.hdr.as_deref().filter(|_| path.is_some()) else {
            return Ok(changed);
        };

        if image.is_gpu() {
            return Ok(changed);
        }

        let (raw, rows, _) = image.native();
        let (width, height) = (surface.image.w as u32, surface.image.h as u32);

        if raw.len() != width as usize * height as usize * 4 {
            return Ok(changed);
        }

        let id = native_texture(surface.id);

        let format = if surface.image.ten_bit {
            Format::AR30
        } else {
            Format::AR24
        };

        // The shader, not the view, decides whether alpha counts (`opaque`).
        let fresh = uploads.texture_as(id, width, height, true, format)?;
        let bounds = Rect::new(0, 0, surface.image.w, surface.image.h);

        // Rebuilding a shadow for a filtered popup does not change the
        // native texture, which still needs only the client's own damage.
        if fresh || previous.map(|p| p.0) != path.map(|p| p.0) {
            let mut upload = surfaces::upload_rects(surface.id, &[bounds], bounds);
            uploads.gpu_upload_boundary(0);
            uploads.write(id, area(bounds), raw, rows)?;
            surfaces::upload_routes(&mut upload, surface.id, &[uploads.write_stats_take(id)]);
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

                surfaces::upload_routes(&mut upload, surface.id, &[uploads.write_stats_take(id)]);

                uploads.gpu_upload_boundary(surface.id);
            }
        }

        Ok(changed)
    }
}

/// Whether texture `id` is a native image of a shown surface painting in output space.
pub(super) fn native_shown(state: &State, id: u32) -> bool {
    if id & NATIVE_TEXTURE == 0 {
        return false;
    }

    let overview = state.render.anim.overview.visible();
    let unified_overview = overview && super::hdr_scene::supports_unified_hdr(state);
    state.surfaces.iter().any(|surface| {
        native_texture(surface.id) == id
            && surface.mapped
            && (surface.rect.is_some() || surface.visual.is_some() || overview || surface.captured)
            && surface.image.hdr.as_deref().is_some_and(|image| {
                image.output_path().is_some()
                    || (unified_overview
                        && crate::render::hdr_surface::hdr_content(image.native().2))
            })
    })
}

pub(super) fn native_texture(id: u32) -> u32 {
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

mod mixed;

pub(super) use mixed::widen_sdr_outputs;
