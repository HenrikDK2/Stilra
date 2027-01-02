//! Submits the painted frame, converting the HDR outputs' damage into PQ codes first.
use crate::hdr_direct;
use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_sys_vulkan_canvas::{Paint, Shown};
use stilra_sys_vulkan_pipelines::shaders::{Color, OPAQUE};
use wm_core_api::layout::Rect;
use wm_core_api::sprite::sprite_rect;
use wm_gpu_scene::hdr::shader;
use wm_gpu_scene::scene::area;
use wm_gpu_scene::scene::visible;
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

/// Submits the painted SDR frame; on an HDR output first converts every
/// damaged rect into output light and PQ codes. With mixed outputs only HDR
/// outputs convert: SDR outputs keep the SDR frame, the CPU path's per-output split.
pub fn submit(state: &State, paint: Paint<'_>) -> Result<OwnedFd> {
    let Some(output) = &state.render.output_color else {
        let shade = wm_gpu_paint::display::sdr_shade(state);
        return paint.submit_with_overlay(&shade, wm_gpu_scene::scene::indicator(state, false));
    };

    hdr_direct::with_scratch(|scratch| {
        let frame = shader(&output.frame_transform(), true);
        let scene = wm_gpu_scene::effects::scene(state);
        scratch.prepare(state, &scene, output);

        // Display-only codes, after captures copied the frame: a veil a capture must not
        // show, then the pointer over the frame's SDR codes.
        scratch.shown.clear();
        let veiled = wm_gpu_paint::display::veil_after_capture(state);
        let mut pointer_veil = 0;

        if veiled {
            for &damage in &scratch.pq {
                for (clip, alpha) in state.veil_areas(damage) {
                    scratch.shown.push(Shown::Veil {
                        clip: area(clip),
                        alpha,
                    });
                }
            }

            let pointer = state
                .pointer
                .cursor
                .pass
                .map(|at| sprite_rect(at, state.pointer.cursor.image()));
            let veil =
                pointer.and_then(|rect| state.veil_areas(rect.clip(state.drawn_area())).next());
            pointer_veil = veil.map_or(0, |(_, alpha)| alpha);
        }

        wm_gpu_scene::cursor::shown(state, &scratch.pq, pointer_veil, &mut scratch.shown);

        let icc = output.icc_grid().map(|_| {
            let mut params = frame;
            params.dst[1] = output.icc_peak();
            params
        });

        // Opaque sources only: write PQ codes directly, without the light image.
        let direct = hdr_direct::encodes_directly(
            &scratch.layers,
            &scratch.pq,
            &scratch.shown,
            icc.is_some(),
        );
        let mut light = if direct {
            paint.light_encoded()?
        } else {
            paint.light()?
        };

        for &damage in &scratch.pq {
            // An opaque image over all of `damage` replaces the frame there.
            if !hdr_direct::covered(&scratch.layers, damage) {
                light.frame(area(damage), &frame)?;
                record_pass(1, damage, &frame);
            }

            // Bottom to top, so translucent images blend over lower ones once.
            for layer in &scratch.layers {
                let clip = layer.content.clip(damage);
                if !visible(clip) {
                    continue;
                }

                light.texture(
                    layer.texture,
                    area(layer.buffer),
                    area(clip),
                    &layer.transform,
                )?;
                record_pass(2, clip, &layer.transform);
                let above = layer.above.clip(clip);
                if visible(above) {
                    let mut overlay = frame;
                    overlay.src_tf &= !OPAQUE;
                    light.frame(area(above), &overlay)?;
                    record_pass(1, above, &overlay);
                }
            }
        }

        // SDR outputs beside HDR ones: tuning, then the veil a capture must not show.
        scratch.prepare_sdr(state);
        let tuning = state.render.sdr_output.as_ref().map(|tuned| {
            (
                wm_gpu_paint::color::SDR_LUT,
                shader(&tuned.transform, true),
                scratch.sdr_damage.as_slice(),
            )
        });

        if tuning.is_some() || !scratch.sdr_shade.is_empty() {
            light.tune(tuning, &scratch.sdr_shade)?;
        }

        let result = light.submit(
            scratch.pq.iter().copied().map(area),
            icc.as_ref()
                .map(|params| (wm_gpu_paint::color::HDR_LUT, params)),
            (&frame, &scratch.shown),
            wm_gpu_scene::scene::indicator(state, true),
        );
        // Encoded light has no ENCODE pass.
        if result.is_ok() && !direct && stilra_trace::profile::enabled() {
            for &damage in &scratch.pq {
                record_pass(if icc.is_some() { 4 } else { 3 }, damage, &frame);
            }
        }
        result
    })
}

pub fn record_pass(pass: u64, damage: Rect, color: &Color) {
    stilra_trace::profile::instant!(
        "hdr-pass",
        [
            pass,
            wm_gpu_scene::occlusion::pixels(damage),
            u64::from(color.src_tf),
            u64::from(color.dst_tf),
        ]
    );
}
