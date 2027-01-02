//! Deterministic tests for `sdr_capture_color` 1:1 round-trip, unified HDR mode-switch
//! invalidation when `state.dirty` starts empty, and cropped DMA-BUF overview viewports.
use super::*;
use wm_gpu_scene::hdr_scene::SceneColor;

fn eval_hdr_to_sdr(color: &stilra_sys_vulkan::shaders::Color, signal: [f32; 3]) -> [f32; 3] {
    assert_eq!(color.src_tf & 255, 3, "expected Gamma 2.2 source transfer");
    assert_eq!(color.dst_tf, 3, "expected Gamma 2.2 destination transfer");
    assert_eq!(color.tone, [0.0; 4], "expected no BT.2390 tone mapping");
    for row in &color.rows {
        assert_eq!(row[3], 0.0, "offset lane must stay clear");
    }

    assert_eq!(color.dst[3], 0.0, "dst offset lane must stay clear");

    let light = signal.map(|v| v.clamp(0.0, 1.0).powf(2.2) * color.src[0]);
    let mut rgb = [0, 1, 2].map(|r| {
        color.rows[r][0] * light[0] + color.rows[r][1] * light[1] + color.rows[r][2] * light[2]
    });
    let y = color.dst_y[0] * rgb[0] + color.dst_y[1] * rgb[1] + color.dst_y[2] * rgb[2];
    let peak = color.dst[0].min(color.dst[1]);
    if rgb.iter().any(|&c| c < 0.0 || c > peak) {
        let neutral = y.clamp(0.0, peak);
        if neutral <= 0.0 || neutral >= peak {
            rgb = [neutral; 3];
        } else {
            let mut gain = 1.0_f32;
            for c in rgb {
                if c < 0.0 {
                    gain = gain.min(neutral / (y - c));
                } else if c > peak {
                    gain = gain.min((peak - neutral) / (c - y));
                }
            }

            rgb = rgb.map(|c| (neutral + gain * (c - y)).clamp(0.0, peak));
        }
    }

    let white = peak.max(1e-6);
    rgb.map(|c| (c / white).clamp(0.0, 1.0).powf(1.0 / 2.2))
}

#[stilra_unit::test]
fn sdr_capture_color_round_trips_sdr_and_preserves_pq_luminance() {
    let cases = [
        ("203-default", hdr_settings(203, 1000., 0), None),
        ("604-default", hdr_settings(604, 1000., 0), None),
        ("203-night-vivid", hdr_settings(203, 1000., 50), Some(3500.)),
        ("604-night-vivid", hdr_settings(604, 1000., 50), Some(3500.)),
    ];
    let byte_samples = [
        [255_u8, 255, 255],
        [128, 64, 192],
        [128, 128, 128],
        [255, 0, 0],
        [51, 204, 102],
    ];

    for (name, settings, temp) in cases {
        let white = f32::from(settings.white.unwrap());
        let (_display, mut state, _client) = hdr_state(settings);
        if let Some(kelvin) = temp {
            wm_color_ops::output_color::set_temperature(&mut state, Some(kelvin));
        }

        let output = state.render.output_color.as_ref().unwrap();
        let params = output.hdr_scene_params();
        let capture = output.sdr_capture_color();

        assert_eq!(capture.src[0], params.peak_comp);
        assert_eq!(capture.dst[0], white);
        assert_eq!(capture.dst[1], white);

        for want in byte_samples {
            let rgb = want.map(|v| f32::from(v) / 255.0);
            let h = params.sdr_rgba_to_hdr([rgb[0], rgb[1], rgb[2], 1.0]);
            let out = eval_hdr_to_sdr(&capture, [h[0], h[1], h[2]]);
            let got = out.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            assert_eq!(
                got, want,
                "{name} rgb={want:?}: hdr_to_sdr produced {out:?} ({got:?}) != {want:?}"
            );
            for c in 0..3 {
                let linear_err = (out[c].powf(2.2) - rgb[c].powf(2.2)).abs();
                assert!(
                    linear_err < 1e-5,
                    "{name} rgb={want:?} ch={c}: linear err={linear_err} got={} want={}",
                    out[c],
                    rgb[c]
                );
                let gamma_tol = if want[c] == 0 { 5e-4 } else { 1e-4 };
                assert!(
                    (out[c] - rgb[c]).abs() < gamma_tol,
                    "{name} rgb={want:?} ch={c}: got={} want={}",
                    out[c],
                    rgb[c]
                );
            }
        }

        let mid = [0.5_f32, 0.25, 0.75];
        let h = params.sdr_rgba_to_hdr([mid[0], mid[1], mid[2], 1.0]);
        let out = eval_hdr_to_sdr(&capture, [h[0], h[1], h[2]]);
        for c in 0..3 {
            assert!(
                (out[c] - mid[c]).abs() < 1e-4,
                "{name} midtone ch={c}: got={} want={}",
                out[c],
                mid[c]
            );
        }
    }

    let (_display, state, _client) = hdr_state(hdr_settings(604, 1000., 0));
    let output = state.render.output_color.as_ref().unwrap();
    let params = output.hdr_scene_params();
    let capture = output.sdr_capture_color();

    for nits in [100.0_f32, 203.0_f32] {
        let h = (nits / params.peak_comp).powf(1.0 / 2.2);
        let out = eval_hdr_to_sdr(&capture, [h, h, h]);
        let displayed = out[0].powf(2.2) * 604.0;
        assert!(
            (displayed - nits).abs() < 0.05,
            "capture round-trip for {nits} nits displayed at {displayed} nits"
        );
    }

    let peak_out = eval_hdr_to_sdr(&capture, [1.0, 1.0, 1.0]);
    assert_eq!(peak_out, [1.0, 1.0, 1.0]);
}

#[stilra_unit::test]
fn sync_mode_dirties_drawn_area_even_when_dirty_starts_empty() {
    let (_display, mut state, _client) = hdr_state(hdr_settings(203, 1000., 0));
    let rect = Rect::new(0, 0, 16, 16);
    let mut mode = false;

    state.dirty.clear();
    assert!(!use_unified_hdr_scene(&state));
    assert!(!sync_mode(&mut mode, &mut state));
    assert!(!mode);
    assert!(state.dirty.is_empty());

    // Enter unified HDR with an HDR window, then clear `state.dirty` to prove
    // mode-switch invalidation runs even when `state.dirty` starts empty.
    setup_hdr_window(&mut state, 1, rect, false, true);
    state.dirty.clear();
    assert!(use_unified_hdr_scene(&state));
    assert!(sync_mode(&mut mode, &mut state));
    assert!(mode);
    assert_eq!(
        state.dirty.iter().collect::<Vec<_>>(),
        vec![state.drawn_area()]
    );

    // Steady state does not add spurious damage.
    state.dirty.clear();
    assert!(!sync_mode(&mut mode, &mut state));
    assert!(state.dirty.is_empty());

    // Returning to Direct-to-PQ also invalidates when `state.dirty` starts empty.
    state.surfaces[1].mapped = false;
    state.surfaces[1].rect = None;
    state.dirty.clear();
    assert!(!use_unified_hdr_scene(&state));
    assert!(sync_mode(&mut mode, &mut state));
    assert!(!mode);
    assert_eq!(
        state.dirty.iter().collect::<Vec<_>>(),
        vec![state.drawn_area()]
    );
}

#[stilra_unit::test]
fn scale_crop_viewport_preserves_viewporter_crop_in_overview_thumbnails() {
    let place = Rect::new(200, 100, 400, 225);
    assert_eq!(
        scale_crop_viewport((1920, 1080), (0, 0, 1920, 1080), place),
        place
    );

    let viewport = scale_crop_viewport((1920, 1080), (160, 90, 1600, 900), place);
    assert_eq!(viewport, Rect::new(160, 77, 480, 270));
    let u0 = f64::from(place.x - viewport.x) / f64::from(viewport.w);
    let u1 = f64::from(place.x + place.w - viewport.x) / f64::from(viewport.w);
    assert!((u0 - 160.0 / 1920.0).abs() < 1e-6);
    assert!((u1 - 1760.0 / 1920.0).abs() < 1e-6);
}
