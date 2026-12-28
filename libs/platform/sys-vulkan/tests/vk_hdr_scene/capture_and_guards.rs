//! Regression tests for unified HDR scene capture patches, missing SDR capture
//! transforms, legacy pass-mismatch guards, and non-finite input rejection.
use super::{canvas, full, hdr_params, hdr_to_sdr_color, pq_to_hdr_color};
use std::io::ErrorKind;
use stilra_sys_vulkan::vk::{
    Area, BlurSpec, CapturePlanes, ColorQuad, HdrPostCapture, HdrSceneSubmit,
};

#[test]
fn hdr_layer_capture_patch_converts_through_hdr_to_sdr_at_patch_offset() {
    let (width, height) = (64, 64);
    let Some(mut canvas) = canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(width, height);
    let patch_area = Area {
        x: 16,
        y: 16,
        width: 16,
        height: 16,
    };
    let (w_out, peak_comp) = (604.0, 1000.0);
    let params = hdr_params(w_out, peak_comp);

    let mut uploads = canvas.uploads().unwrap();
    uploads.set_hdr_scene(Some(params)).unwrap();
    uploads
        .capture_output(CapturePlanes::Scene, Some(area), std::iter::once(area))
        .unwrap();

    let mut patch = uploads.layer(patch_area).unwrap();
    assert_eq!(patch.hdr_scene_params(), Some(params));
    patch.fill_sdr(patch_area, [0.6, 0.3, 0.1, 1.0]).unwrap();
    let patch_img = patch.finish();
    uploads.patch_capture(patch_img).unwrap();

    let mut paint = uploads.hdr_scene(params).unwrap();
    paint.fill_sdr(area, [0.1, 0.1, 0.1, 1.0]).unwrap();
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

    let regions: Vec<(Area, Vec<u8>)> = canvas
        .captured_output()
        .unwrap()
        .map(|(r, bytes)| (r, bytes.to_vec()))
        .collect();
    assert_eq!(regions.len(), 1);
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * width as usize + x) * 4;
        regions[0].1[i..i + 4].try_into().unwrap()
    };

    // Outside the patch (including adjacent boundary pixels): uniform dark gray (~26).
    for (x, y) in [(4, 4), (15, 15), (32, 32)] {
        let [b, g, r, a] = px(x, y);
        assert_eq!(a, 255);
        assert!((r as i32 - 26).abs() <= 3, "bg ({x},{y}) r={r}");
        assert!((g as i32 - 26).abs() <= 3, "bg ({x},{y}) g={g}");
        assert!((b as i32 - 26).abs() <= 3, "bg ({x},{y}) b={b}");
    }

    // Inside the patch (corners and center): converted BGRA8 from Gamma 2.2 H [0.6, 0.3, 0.1].
    for (x, y) in [(16, 16), (24, 24), (31, 31)] {
        let [b, g, r, a] = px(x, y);
        assert_eq!(a, 255, "patch ({x},{y}) alpha must be opaque BGRA8");
        assert!((r as i32 - 153).abs() <= 4, "patch ({x},{y}) r={r}");
        assert!((g as i32 - 77).abs() <= 4, "patch ({x},{y}) g={g}");
        assert!((b as i32 - 26).abs() <= 4, "patch ({x},{y}) b={b}");
    }

    // Passing a Kind::HdrLayer capture patch to legacy SDR Paint::submit must fail.
    let mut uploads = canvas.uploads().unwrap();
    uploads.set_hdr_scene(Some(params)).unwrap();
    uploads
        .capture_output(CapturePlanes::Scene, Some(area), std::iter::once(area))
        .unwrap();
    let mut patch = uploads.layer(patch_area).unwrap();
    patch.fill_sdr(patch_area, [0.5, 0.5, 0.5, 1.0]).unwrap();
    let patch_img = patch.finish();
    uploads.patch_capture(patch_img).unwrap();
    assert!(uploads.paint().unwrap().submit().is_err());
}

#[test]
fn active_sdr_capture_without_transform_errors_without_marking_submitted() {
    let Some(mut canvas) = canvas(16, 16) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(16, 16);
    let params = hdr_params(203.0, 1000.0);

    for planes in [CapturePlanes::Scene, CapturePlanes::SceneAndPq] {
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .capture_output(planes, Some(area), std::iter::once(area))
            .unwrap();
        let mut paint = uploads.hdr_scene(params).unwrap();
        paint.fill_sdr(area, [0.2, 0.3, 0.4, 1.0]).unwrap();
        let err = paint
            .submit_hdr_scene([area], HdrSceneSubmit::default())
            .expect_err("missing sdr_capture must fail when capture is active");
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
        assert!(canvas.captured_output().unwrap().next().is_none());
        assert!(canvas.captured_codes().unwrap().is_none());
        assert!(!canvas.uploads().unwrap().has_capture_storage());
    }
}

#[test]
fn legacy_submit_and_light_reject_active_hdr_scene_pass() {
    let Some(mut canvas) = canvas(16, 16) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(16, 16);
    let params = hdr_params(203.0, 1000.0);

    let uploads = canvas.uploads().unwrap();
    assert!(uploads.hdr_scene(params).unwrap().submit().is_err());

    let uploads = canvas.uploads().unwrap();
    assert!(
        uploads
            .hdr_scene(params)
            .unwrap()
            .submit_with_overlay(&[], std::iter::empty())
            .is_err()
    );

    let uploads = canvas.uploads().unwrap();
    assert!(uploads.hdr_scene(params).unwrap().light().is_err());

    let uploads = canvas.uploads().unwrap();
    assert!(uploads.hdr_scene(params).unwrap().light_encoded().is_err());

    // Subsequent valid HDR scene submission still succeeds with intact target layout.
    let uploads = canvas.uploads().unwrap();
    let mut paint = uploads.hdr_scene(params).unwrap();
    paint.fill_sdr(area, [0.25, 0.25, 0.25, 1.0]).unwrap();
    let fence = paint
        .submit_hdr_scene([area], HdrSceneSubmit::default())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
}

#[test]
fn hdr_scene_rejects_non_finite_matrix_and_opacity() {
    let Some(mut canvas) = canvas(16, 16) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(16, 16);
    let mut bad_matrix = hdr_params(203.0, 1000.0);
    bad_matrix.sdr_to_hdr[1][2] = f32::NAN;

    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.set_hdr_scene(Some(bad_matrix)).is_err());
    assert!(uploads.hdr_layer(area, bad_matrix).is_err());

    let valid = hdr_params(203.0, 1000.0);
    uploads.texture(1, 16, 16, false).unwrap();
    let pixels = vec![128u8; 16 * 16 * 4];
    uploads.write(1, area, &pixels, &[]).unwrap();

    let mut paint = uploads.hdr_scene(valid).unwrap();
    let pq_color = pq_to_hdr_color(203.0, 1000.0);
    for opacity in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let err = paint
            .color_quad(
                1,
                ColorQuad {
                    viewport: area,
                    clip: area,
                    color: &pq_color,
                    opacity,
                    opaque: true,
                },
            )
            .expect_err("non-finite opacity must be rejected");
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }
}

#[test]
fn blur_opaque_into_returns_false_when_hdr_scene_is_active() {
    let Some(mut canvas) = canvas(64, 64) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(64, 64);
    let spec = BlurSpec {
        scale: 4,
        sigma: 1.5,
        reach: 4,
        frost: 0,
        smooth: true,
    };
    let params = hdr_params(203.0, 1000.0);

    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, area.width, area.height, false).unwrap();
    let pixels = vec![128u8; (area.width * area.height * 4) as usize];
    uploads.write(1, area, &pixels, &[]).unwrap();
    uploads.blur_cache(2, area, spec).unwrap();

    // While an HDR scene is active, opaque BGRA8 textures must take the normal
    // layer -> BLIT_HDR -> blur_into path instead of entering blur.frag raw.
    uploads.set_hdr_scene(Some(params)).unwrap();
    assert!(
        !uploads
            .blur_opaque_into(2, (1, area), area, area, spec)
            .unwrap()
    );
    assert!(uploads.cached(2, spec).is_none());

    // Clearing HDR scene mode restores the fast path for the exact same input.
    uploads.set_hdr_scene(None).unwrap();
    assert!(
        uploads
            .blur_opaque_into(2, (1, area), area, area, spec)
            .unwrap()
    );
    assert!(uploads.cached(2, spec).is_some());

    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
}

#[test]
fn hdr_scene_drops_dead_sdr_target_and_sdr_fallback_reallocates_cleanly() {
    let Some(mut canvas) = canvas(16, 16) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(16, 16);
    let params = hdr_params(203.0, 1000.0);

    // Fresh canvas allocates no SDR OutputTarget until an SDR pass runs.
    assert_eq!(canvas.memory().canvas, 0);
    assert!(canvas.dump().is_err());

    // Unified HDR scene never allocates Canvas::target.
    let mut paint = canvas.uploads().unwrap().hdr_scene(params).unwrap();
    paint.fill_sdr(area, [0.2, 0.4, 0.6, 1.0]).unwrap();
    let fence = paint
        .submit_hdr_scene([area], HdrSceneSubmit::default())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    assert_eq!(canvas.memory().canvas, 0);
    assert!(canvas.dump_codes().unwrap().is_some());

    // Switching to SDR lazily allocates Canvas::target and supports readback.
    let mut paint = canvas.uploads().unwrap().paint().unwrap();
    paint.overwrite(area, [0.0, 0.5, 1.0, 1.0]).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    assert!(canvas.memory().canvas > 0);
    let pixels = canvas.dump().unwrap();
    assert_eq!(pixels.len(), 16 * 16 * 4);

    // Re-entering unified HDR scene frees the now-dead private SDR target.
    let mut paint = canvas.uploads().unwrap().hdr_scene(params).unwrap();
    paint.fill_sdr(area, [0.5, 0.5, 0.5, 1.0]).unwrap();
    let fence = paint
        .submit_hdr_scene([area], HdrSceneSubmit::default())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    assert_eq!(canvas.memory().canvas, 0);
}
