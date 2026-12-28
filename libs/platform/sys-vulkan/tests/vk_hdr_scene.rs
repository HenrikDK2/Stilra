//! Unified 10-bpc Gamma 2.2 HDR compositing integration tests (`A2B10G10R10_UNORM`):
//! exercises SDR fill/blit/rounded, PQ `color_quad`, translucent blending, HDR backdrop
//! blur/frost, `ENCODE_HDR` scanout, `HDR_TO_SDR` capture readback (`W_out = 604` nits),
//! lazy `sdr_capture` release, and invalid-input rejection. Skips cleanly without a
//! Vulkan driver (matching `vk_hdr_frame.rs`).
use std::rc::Rc;
use stilra_sys_vulkan::shaders::{Color, OPAQUE, Rounded};
use stilra_sys_vulkan::vk::{
    Area, BlurSpec, Canvas, CapturePlanes, ColorQuad, Device, Format, HdrPostCapture,
    HdrSceneParams, HdrSceneSubmit, QuadPipelines,
};

#[path = "vk_hdr_scene/capture_and_guards.rs"]
mod capture_and_guards;

fn full(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn available<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            let reason = error.to_string();
            if reason.starts_with("no matching Vulkan 1.2 device")
                || reason == "could not load libvulkan.so.1"
                || reason == "vkCreateInstance: VkResult -9"
            {
                eprintln!("skipped: {error}");
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

fn canvas(width: u32, height: u32) -> Option<Canvas> {
    let device = Rc::new(available(Device::open(0)).expect("open Vulkan device")?);
    let graphics = Rc::new(QuadPipelines::new(device).unwrap());
    Some(Canvas::new(graphics, width, height).unwrap())
}

fn pq_encode(nits: f32) -> f32 {
    if nits <= 0.0 {
        return 0.0;
    }

    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let v = (nits / 10000.0).min(1.0).powf(m1);
    let d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    (m2 * (1.0 + d).ln()).exp()
}

fn hdr_params(w_out: f32, peak_comp: f32) -> HdrSceneParams {
    let scale = w_out / peak_comp;
    HdrSceneParams {
        peak_comp,
        sdr_white_g22: scale.powf(1.0 / 2.2),
        sdr_to_hdr: [
            [scale, 0.0, 0.0, 0.2627],
            [0.0, scale, 0.0, 0.6780],
            [0.0, 0.0, scale, 0.0593],
        ],
    }
}

fn pq_to_hdr_color(w_out: f32, peak_comp: f32) -> Color {
    let weights = [0.2627, 0.6780, 0.0593];
    Color {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
        src: [w_out, 10000.0, 1.0, 0.0],
        dst: [w_out, peak_comp, 1.0, 0.0],
        src_y: weights,
        src_tf: 1 | OPAQUE,
        dst_y: weights,
        dst_tf: 1,
        tone: [0.0; 4],
    }
}

fn hdr_to_sdr_color(w_out: f32, peak_comp: f32) -> Color {
    let weights = [0.2627, 0.6780, 0.0593];
    let span = pq_encode(peak_comp);
    let max_lum = pq_encode(w_out) / span;
    Color {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
        src: [peak_comp, peak_comp, 1.0, 0.0],
        dst: [w_out, w_out, 1.0, 0.0],
        src_y: weights,
        src_tf: 3, // GAMMA22
        dst_y: weights,
        dst_tf: 3, // GAMMA22
        tone: [0.0, span, max_lum, 0.0],
    }
}

fn paint_unified_frame(canvas: &mut Canvas, width: u32, height: u32, w_out: f32, peak_comp: f32) {
    let area = full(width, height);
    let params = hdr_params(w_out, peak_comp);

    let pq_100 = (pq_encode(100.0) * 1023.0).round() as u32;
    let pq_word = (3 << 30) | (pq_100 << 20) | (pq_100 << 10) | pq_100;
    let pq_pixels: Vec<u8> = std::iter::repeat_n(pq_word.to_le_bytes(), (width * height) as usize)
        .flatten()
        .collect();
    let sdr_pixels: Vec<u8> = std::iter::repeat_n([64u8, 64, 64, 128], (width * height) as usize)
        .flatten()
        .collect();

    let mut uploads = canvas.uploads().unwrap();
    uploads
        .texture_as(1, width, height, false, Format::AR30)
        .unwrap();
    uploads.write(1, area, &pq_pixels, &[]).unwrap();
    uploads.texture(2, width, height, true).unwrap();
    uploads.write(2, area, &sdr_pixels, &[]).unwrap();
    uploads.set_hdr_scene(Some(params)).unwrap();
    uploads
        .capture_output(CapturePlanes::SceneAndPq, Some(area), std::iter::once(area))
        .unwrap();

    let blur_rect = Area {
        x: 32,
        y: 32,
        width: 32,
        height: 32,
    };
    let mut layer = uploads.layer(area).unwrap();
    assert_eq!(layer.hdr_scene_params(), Some(params));
    layer.fill_sdr(area, [0.2, 0.4, 0.6, 1.0]).unwrap();
    let layer_img = layer.finish();
    let spec = BlurSpec {
        scale: 4,
        sigma: 1.5,
        reach: 4,
        frost: 0,
        smooth: true,
    };
    let blurred = uploads.blur(&layer_img, blur_rect, spec).unwrap();

    let mut paint = uploads.hdr_scene(params).unwrap();
    assert_eq!(paint.hdr_scene_params(), Some(params));
    paint.fill_sdr(area, [0.1, 0.1, 0.1, 1.0]).unwrap();
    let pq_rect = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let pq_color = pq_to_hdr_color(w_out, peak_comp);
    paint
        .color_quad(
            1,
            ColorQuad {
                viewport: pq_rect,
                clip: pq_rect,
                color: &pq_color,
                opacity: 1.0,
                opaque: true,
            },
        )
        .unwrap();
    let rounded_rect = Area {
        x: 32,
        y: 0,
        width: 32,
        height: 32,
    };
    paint
        .rounded(
            2,
            rounded_rect,
            rounded_rect,
            Rounded {
                border: params.sdr_rgba_to_hdr([1.0, 1.0, 1.0, 1.0]),
                size: [32.0, 32.0],
                radius: 4.0,
                width: 1.0,
                opacity: 1.0,
            },
        )
        .unwrap();
    paint.frosted(&blurred, 2, blur_rect, blur_rect).unwrap();

    let sdr_xform = hdr_to_sdr_color(w_out, peak_comp);
    let fence = paint
        .submit_hdr_scene(
            [area],
            HdrSceneSubmit {
                icc: None,
                sdr_capture: Some(&sdr_xform),
                post_capture: HdrPostCapture::default(),
                dither: true,
            },
        )
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
}

#[test]
fn unified_hdr_scene_composites_sdr_pq_blur_and_captures_sdr() {
    let (width, height) = (64, 64);
    let Some(mut canvas) = canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(width, height);
    let w_out = 604.0;
    let peak_comp = 1000.0;
    paint_unified_frame(&mut canvas, width, height, w_out, peak_comp);

    let pq_cap = canvas
        .captured_codes()
        .unwrap()
        .expect("PQ capture present");
    assert_eq!((pq_cap.0.width, pq_cap.0.height), (width, height));
    assert!(pq_cap.1.iter().any(|&b| b != 0));

    let sdr_regions: Vec<(Area, Vec<u8>)> = canvas
        .captured_output()
        .unwrap()
        .map(|(r, bytes)| (r, bytes.to_vec()))
        .collect();
    assert_eq!(sdr_regions.len(), 1);
    let pixel_offset = (8 * width as usize + 8) * 4;
    let b = sdr_regions[0].1[pixel_offset] as f32 / 255.0;
    let displayed_nits = w_out * b.powf(2.2);
    assert!(
        (displayed_nits - 100.0).abs() < 4.0,
        "100-nit PQ pixel captured at W_out=604 should reproduce ~100 nits, got {displayed_nits}"
    );

    let stage_bytes_with_capture = canvas.memory().output_stage;
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .capture_output(CapturePlanes::Disabled, None, std::iter::empty())
        .unwrap();
    let paint = uploads.hdr_scene(hdr_params(w_out, peak_comp)).unwrap();
    let fence = paint
        .submit_hdr_scene([area], HdrSceneSubmit::default())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    assert!(
        canvas.memory().output_stage < stage_bytes_with_capture,
        "disabling capture must free lazy sdr_capture"
    );
}

#[test]
fn hdr_scene_rejects_invalid_params_and_mismatched_passes() {
    let Some(mut canvas) = canvas(16, 16) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(16, 16);

    // Invalid peak_comp rejected before opening a pass.
    let mut uploads = canvas.uploads().unwrap();
    let bad = HdrSceneParams {
        peak_comp: 0.0,
        sdr_white_g22: 1.0,
        sdr_to_hdr: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };
    assert!(uploads.set_hdr_scene(Some(bad)).is_err());

    // color_quad and submit_hdr_scene rejected on an SDR BGRA8 pass.
    let mut paint = uploads.paint().unwrap();
    assert!(paint.hdr_scene_params().is_none());
    let pq_color = pq_to_hdr_color(203.0, 1000.0);
    assert!(
        paint
            .color_quad(
                1,
                ColorQuad {
                    viewport: area,
                    clip: area,
                    color: &pq_color,
                    opacity: 1.0,
                    opaque: true,
                },
            )
            .is_err()
    );

    assert!(
        paint
            .submit_hdr_scene([area], HdrSceneSubmit::default())
            .is_err()
    );
}
