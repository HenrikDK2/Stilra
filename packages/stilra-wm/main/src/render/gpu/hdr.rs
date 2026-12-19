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
use crate::backend::sprite::sprite_rect;
use crate::profile::surfaces;
use crate::render::Damage;
use crate::render::hdr_surface::Image;
use crate::state::{State, Surface};
use std::collections::HashMap;
use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_color::Transform;
use stilra_sys_vulkan::shaders::Color;
use stilra_sys_vulkan::vk::{Area, Format, Paint, Shown, Uploads};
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

        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("hdr-gpu-skip-swap") && image.is_gpu() {
            stilra_sys::opt_active!("hdr-gpu-skip-swap");
            return Ok(changed);
        }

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

/// Damage on SDR outputs beside an HDR output, which SDR tuning shades.
fn sdr_damage(state: &State) -> Vec<Area> {
    let heads = state.outputs.iter().filter(|output| !output.hdr);
    let areas: Vec<Rect> = heads.map(|output| output.canvas).collect();

    state
        .dirty
        .iter()
        .flat_map(|damage| areas.iter().map(move |area| damage.clip(*area)))
        .map(|damage| damage.clip(state.bounds()))
        .filter(|damage| visible(*damage))
        .map(area)
        .collect()
}

/// The veil over SDR outputs' `damage` after the capture copy, as black fills.
fn sdr_shade(state: &State, damage: &[Area]) -> Vec<(Area, [f32; 4])> {
    if !super::display::veil_after_capture(state) {
        return Vec::new();
    }

    let rects = damage
        .iter()
        .map(|a| Rect::new(a.x, a.y, a.width as i32, a.height as i32));

    rects
        .flat_map(move |rect| state.veil_areas(rect))
        .map(|(rect, alpha)| (area(rect), [0., 0., 0., f32::from(alpha) / 255.]))
        .collect()
}

/// Where the frame is PQ: every HDR output when outputs mix, else the whole canvas.
pub(super) fn pq_areas(state: &State) -> Vec<Rect> {
    if !state.mixed_hdr() {
        return vec![state.bounds()];
    }

    let heads = state.outputs.iter().filter(|output| output.hdr);

    heads.map(|output| output.canvas).collect()
}

fn pq_damage(state: &State, bounds: Rect) -> Vec<Rect> {
    let single = [state.bounds()];
    let mixed;
    let areas: &[Rect] = if !state.mixed_hdr() {
        &single
    } else {
        mixed = pq_areas(state);
        &mixed
    };
    state
        .dirty
        .iter()
        .flat_map(|damage| areas.iter().map(move |area| damage.clip(*area)))
        .map(|damage| damage.clip(bounds))
        .filter(|damage| visible(*damage))
        .collect()
}

/// Submits the painted SDR frame; on an HDR output first converts every
/// damaged rect into output light and PQ codes. With mixed outputs only HDR
/// outputs convert: SDR outputs keep the SDR frame, the CPU path's per-output split.
pub(super) fn submit(state: &State, paint: Paint<'_>) -> Result<OwnedFd> {
    let Some(output) = &state.render.output_color else {
        let shade = super::display::sdr_shade(state);
        return paint.submit_with_overlay(&shade, super::scene::indicator(state, false));
    };

    let frame = shader(&output.frame_transform(), true);
    let scene = super::effects::scene(state);
    let pq = pq_damage(state, scene.bounds);

    // Display-only codes, after captures copied the frame: a veil a capture must not
    // show, then the pointer over the frame's SDR codes.
    let mut shown = Vec::new();
    let veiled = super::display::veil_after_capture(state);
    let mut pointer_veil = 0;

    if veiled {
        for &damage in &pq {
            for (clip, alpha) in state.veil_areas(damage) {
                shown.push(Shown::Veil {
                    clip: area(clip),
                    alpha,
                });
            }
        }

        let pointer = state
            .cursor
            .pass
            .map(|at| sprite_rect(at, state.cursor.image()));
        let veil = pointer.and_then(|rect| state.veil_areas(rect.clip(state.bounds())).next());
        pointer_veil = veil.map_or(0, |(_, alpha)| alpha);
    }

    super::cursor::shown(state, &pq, pointer_veil, &mut shown);

    let icc = output.icc_grid().map(|_| {
        let mut params = frame;
        params.dst[1] = output.icc_peak();
        params
    });

    // Opaque sources only: write PQ codes directly, without the light image.
    // opt-switch: owner=lead since=2026-12-16
    let direct = stilra_sys::opt!("hdr-direct-encode")
        && super::hdr_direct::encodes_directly(&scene, state, &pq, &shown, icc.is_some());
    let mut light = if direct {
        paint.light_encoded()?
    } else {
        paint.light()?
    };

    for &damage in &pq {
        // An opaque image over all of `damage` replaces the frame there.
        if !super::hdr_direct::covered(&scene, state, damage) {
            light.frame(area(damage), &frame)?;
            record_pass(1, damage, &frame);
        }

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
            record_pass(2, clip, &transform);
        }
    }

    // SDR outputs beside HDR ones: tuning, then the veil a capture must not show.
    let sdr = if state.mixed_hdr() {
        sdr_damage(state)
    } else {
        Vec::new()
    };
    let shade = sdr_shade(state, &sdr);
    let tuning = state
        .render
        .sdr_output
        .as_ref()
        .map(|tuned| (super::color::LUT, shader(&tuned.transform, true), sdr));

    if tuning.is_some() || !shade.is_empty() {
        light.tune(tuning, shade)?;
    }

    let result = light.submit(
        pq.iter().copied().map(area),
        icc.as_ref().map(|params| (super::color::LUT, params)),
        (&frame, &shown),
        super::scene::indicator(state, true),
    );
    // Encoded light has no ENCODE pass.
    if result.is_ok() && !direct && stilra_trace::profile::enabled() {
        for damage in pq {
            record_pass(if icc.is_some() { 4 } else { 3 }, damage, &frame);
        }
    }
    result
}

fn record_pass(pass: u64, damage: Rect, color: &Color) {
    stilra_trace::profile::instant!(
        "hdr-pass",
        [
            pass,
            super::occlusion::pixels(damage),
            u64::from(color.src_tf),
            u64::from(color.dst_tf),
        ]
    );
}

/// Mixed outputs: the dump shows SDR outputs from the SDR target, each 8-bit code
/// widened to ten bits as the CPU path's mixed dump does. The share indicator is
/// display-only: the light pass draws it over HDR outputs' codes, never into the SDR
/// target (captures read it), so SDR outputs get it here.
pub(super) fn widen_sdr_outputs(state: &State, codes: &mut [u8], sdr: &[u8]) {
    let width = state.w as usize;
    let wide = |code: u8| u32::from(code) * 4 + (u32::from(code) >> 6);
    let pack = |[blue, green, red, _]: [u8; 4]| wide(red) << 20 | wide(green) << 10 | wide(blue);

    for output in state.outputs.iter().filter(|output| !output.hdr) {
        let area = output.canvas.clip(state.bounds());
        widen_area(codes, sdr, width, area, &pack);

        for strip in &state.capture.indicator.strips {
            let rect = strip.rect.clip(area);
            let word = pack(strip.pixel(false, false).to_le_bytes()).to_le_bytes();

            for y in rect.y..rect.y + rect.h {
                let start = (y as usize * width + rect.x as usize) * 4;
                let row = codes.get_mut(start..start + rect.w.max(0) as usize * 4);

                for code in row.into_iter().flat_map(|row| row.as_chunks_mut::<4>().0) {
                    *code = word;
                }
            }
        }
    }
}

fn widen_area(
    codes: &mut [u8],
    sdr: &[u8],
    width: usize,
    area: Rect,
    pack: &dyn Fn([u8; 4]) -> u32,
) {
    for y in area.y..area.y + area.h {
        let start = (y as usize * width + area.x as usize) * 4;
        let end = start + area.w as usize * 4;
        let (Some(words), Some(pixels)) = (codes.get_mut(start..end), sdr.get(start..end)) else {
            continue;
        };

        for (word, pixel) in words
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            *word = pack(*pixel).to_le_bytes();
        }
    }
}
