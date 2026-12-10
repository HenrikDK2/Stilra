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

/// Mixed HDR the CPU path still composes: SDR tuning, a frame capture, a capture
/// indicator or the pointer in the light pass (their passes write one encoding for
/// every output).
pub(super) fn mixed_on_cpu(state: &State) -> bool {
    state.mixed_hdr()
        && (state.sdr_output.is_some()
            || state.capture.reads_frame()
            || !state.capture.indicator.strips.is_empty()
            || state.cursor.pass.is_some())
}

/// Where the frame is PQ: every HDR output when outputs mix, else the whole canvas.
pub(super) fn pq_areas(state: &State) -> Vec<Rect> {
    if !state.mixed_hdr() {
        return vec![state.bounds()];
    }

    let heads = state.outputs.iter().filter(|output| output.hdr);

    heads.map(|output| output.canvas).collect()
}

/// Submits the painted SDR frame; on an HDR output first converts every
/// damaged rect into output light and PQ codes. With mixed outputs only HDR
/// outputs convert: SDR outputs keep the SDR frame, the CPU path's per-output split.
pub(super) fn submit(state: &State, paint: Paint<'_>) -> Result<OwnedFd> {
    let Some(output) = &state.output_color else {
        return paint.submit_with_overlay(super::scene::indicator(state, false));
    };

    let mut light = paint.light()?;
    let frame = shader(&output.frame_transform(), true);
    let scene = super::effects::scene(state);
    let areas = pq_areas(state);
    let pq: Vec<Rect> = state
        .dirty
        .iter()
        .flat_map(|damage| areas.iter().map(move |area| damage.clip(*area)))
        .map(|damage| damage.clip(scene.bounds))
        .filter(|damage| visible(*damage))
        .collect();

    for &damage in &pq {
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
        pq.iter().copied().map(area),
        icc.as_ref().map(|params| (super::color::LUT, params)),
        super::scene::indicator(state, true),
    )
}

/// Mixed outputs: the dump shows SDR outputs from the SDR target, each 8-bit code
/// widened to ten bits as the CPU path's mixed dump does.
pub(super) fn widen_sdr_outputs(state: &State, codes: &mut [u8], sdr: &[u8]) {
    let width = state.w as usize;
    let wide = |code: u8| u32::from(code) * 4 + (u32::from(code) >> 6);

    for output in state.outputs.iter().filter(|output| !output.hdr) {
        let area = output.canvas.clip(state.bounds());

        for y in area.y..area.y + area.h {
            let start = (y as usize * width + area.x as usize) * 4;
            let end = start + area.w as usize * 4;
            let (Some(words), Some(pixels)) = (codes.get_mut(start..end), sdr.get(start..end))
            else {
                continue;
            };

            for (word, pixel) in words
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pixels.as_chunks::<4>().0)
            {
                let [blue, green, red, _] = *pixel;
                let packed = wide(red) << 20 | wide(green) << 10 | wide(blue);
                *word = packed.to_le_bytes();
            }
        }
    }
}
