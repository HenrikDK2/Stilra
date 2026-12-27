//! Pure-CPU unit tests for the unified 10-bpc Gamma 2.2 HDR shaders, push-constant
//! layouts, inverse-paired blue-noise dither, and `HDR_TO_SDR` `W_out` preservation.
use super::*;
use crate::shaders::{
    BLIT_HDR, BLUR_HDR, COLOR_HDR, Color, ENCODE_HDR, FROSTED_HDR, HDR_TO_SDR, ICC_HDR, ROUNDED_HDR,
};
use stilra_sys_vulkan_api::vk::HdrSceneParams;

const SPIRV_MAGIC: u32 = 0x0723_0203;

/// Blue-noise tile matching `shaders/blue.glsl`.
const BLUE: [u32; 64] = [
    0xe88d5602, 0x86b27a1e, 0x805a0140, 0x2a624815, 0x4214b9f3, 0x63f451bc, 0x32c391da, 0x99c2e2b5,
    0x61cb7f3c, 0x12268ade, 0xef206ea7, 0x52780a6b, 0x752ea6d6, 0x4dcaab07, 0x96cf3afe, 0x1dfba341,
    0x9cf70c68, 0x9a6a38ec, 0x540982bd, 0xb68724dc, 0x55448fe1, 0x0fdd7d22, 0xafe35e2d, 0x3650c972,
    0xd281be17, 0x8e46c5b1, 0x891ba5ea, 0xa0ee0333, 0x00e72c5b, 0x57f81967, 0xf945ce71, 0x7bd365bb,
    0x3e6da9ff, 0xb43095a4, 0x537e2905, 0x4390219d, 0xd58c1fc7, 0xe07c4af2, 0x0de993c1, 0x0bb33bd9,
    0x0eba4f76, 0x5f11c45c, 0xc866a839, 0xdf60f674, 0x8437f59f, 0x859ee528, 0x2f491afd, 0x2b881898,
    0xdb975d08, 0x233fae73, 0xb0e677d0, 0xcc4bbf59, 0xc016b7e4, 0x58f1044c, 0xd78b10b8, 0x6caaf006,
    0xfc254783, 0x6fc69464, 0x69274e9b, 0x341c793d, 0xa270d4ad, 0x3113d835, 0xfaaccded, 0xeb92d1a1,
];

fn threshold(x: usize, y: usize) -> f32 {
    let index = (y & 15) * 16 + (x & 15);
    let rank = (BLUE[index >> 2] >> ((index & 3) * 8)) & 0xff;
    (rank as f32 + 0.5) / 256.0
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
    let log_ratio = if d.abs() < 0.001 {
        d * (1.0 - 0.5 * d)
    } else {
        (1.0 + d).ln()
    };

    (m2 * log_ratio).exp()
}

fn pq_decode(signal: f32) -> f32 {
    if signal <= 0.0 {
        return 0.0;
    }

    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let t = signal.min(1.0).ln() / m2;
    let d = if t.abs() < 0.001 {
        t * (1.0 + 0.5 * t)
    } else {
        t.exp() - 1.0
    };

    10000.0 * ((1.0 - c1 + d).max(0.0) / ((c2 - c3) - c3 * d)).powf(1.0 / m1)
}

fn bt2390_map_nits(luminance: f32, src_max: f32, dst_max: f32) -> f32 {
    let span = pq_encode(src_max);
    let max_lum = pq_encode(dst_max) / span;
    let x = (pq_encode(luminance) / span).clamp(0.0, 1.0);
    let k = 1.5 * max_lum - 0.5;
    let roll = if x < k {
        x
    } else {
        let t = (x - k) / (1.0 - k);
        let u = 1.0 - t;
        u * u * ((1.0 + 2.0 * t) * k + t * (1.0 - k)) + t * t * (3.0 - 2.0 * t) * max_lum
    };
    pq_decode(span * roll)
}

#[test]
fn all_hdr_scene_spirv_modules_are_valid_and_nonempty() {
    let modules: [(&str, &[u32]); 8] = [
        ("BLIT_HDR", BLIT_HDR),
        ("ROUNDED_HDR", ROUNDED_HDR),
        ("COLOR_HDR", COLOR_HDR),
        ("ENCODE_HDR", ENCODE_HDR),
        ("ICC_HDR", ICC_HDR),
        ("HDR_TO_SDR", HDR_TO_SDR),
        ("BLUR_HDR", BLUR_HDR),
        ("FROSTED_HDR", FROSTED_HDR),
    ];

    for (name, words) in modules {
        assert!(words.len() >= 5, "{name} SPIR-V header too short");
        assert_eq!(words[0], SPIRV_MAGIC, "{name} bad SPIR-V magic");
    }
}

#[test]
fn push_constant_structs_fit_vulkan_128_byte_limit() {
    use std::mem::{align_of, size_of};

    assert!(size_of::<BlitHdr>() <= 128 && align_of::<BlitHdr>() == 4);
    assert!(size_of::<RoundedHdr>() <= 128 && align_of::<RoundedHdr>() == 4);
    assert!(size_of::<EncodeHdr>() <= 32 && align_of::<EncodeHdr>() == 4);
    assert!(size_of::<BlurHdr>() <= 128 && align_of::<BlurHdr>() == 4);
    assert!(size_of::<FrostedHdr>() <= 128 && align_of::<FrostedHdr>() == 4);
    assert_eq!(size_of::<Color>(), 128);
}

#[test]
fn gamma22_h_roundtrip_and_inverse_blue_noise_cancel_bias() {
    let peak_comp = 1000.0_f32;
    let mut sum_err_inverse = 0.0_f64;
    let mut max_abs_err_inverse = 0.0_f32;
    let mut max_abs_err_same_sign = 0.0_f32;

    for &nits in &[1.0_f32, 10.0, 50.0, 100.0, 203.0, 400.0, 604.0, 999.0] {
        let ideal_pq = pq_encode(nits) * 1023.0;
        let mut tile_inv = 0.0_f64;
        for y in 0..16 {
            for x in 0..16 {
                let th = threshold(x, y);
                let h_exact = (nits / peak_comp).clamp(0.0, 1.0).powf(1.0 / 2.2);
                let h_q = (h_exact * 1023.0 + th).floor().min(1023.0) / 1023.0;
                let light = peak_comp * h_q.powf(2.2);
                let pq_sig = pq_encode(light);

                let pq_inv = (pq_sig * 1023.0 + (1.0 - th)).floor().min(1023.0);
                let pq_same = (pq_sig * 1023.0 + th).floor().min(1023.0);

                tile_inv += f64::from(pq_inv - ideal_pq);
                max_abs_err_inverse = max_abs_err_inverse.max((pq_inv - ideal_pq).abs());
                max_abs_err_same_sign = max_abs_err_same_sign.max((pq_same - ideal_pq).abs());
            }
        }

        let tile_mean = tile_inv / 256.0;
        assert!(
            tile_mean.abs() < 0.15,
            "tile mean PQ error too large at {nits} nits: {tile_mean}"
        );
        sum_err_inverse += tile_mean;
    }

    assert!(
        (sum_err_inverse / 8.0).abs() < 0.05,
        "average inverse-dither PQ bias should stay near zero"
    );
    assert!(
        max_abs_err_inverse <= max_abs_err_same_sign,
        "inverse pairing should not worsen peak PQ error ({max_abs_err_inverse} vs {max_abs_err_same_sign})"
    );
}

#[test]
fn hdr_to_sdr_preserves_w_out_luminance_for_100_nits_at_604_white() {
    let peak_comp = 1000.0_f32;
    let w_out = 604.0_f32;
    let input_nits = 100.0_f32;

    // 1. 100-nit PQ surface written into 10-bpc Gamma 2.2 H (1.0 = peak_comp).
    let pq_10 = (pq_encode(input_nits) * 1023.0).round() / 1023.0;
    let nits_in = pq_decode(pq_10);
    let h_10 = ((nits_in / peak_comp).powf(1.0 / 2.2) * 1023.0).round() / 1023.0;

    // 2. hdr_to_sdr decodes Gamma 2.2 H -> linear nits -> BT.2390 targeting W_out=604 -> 8-bit Gamma 2.2.
    let linear_nits = peak_comp * h_10.powf(2.2);
    let mapped_nits = bt2390_map_nits(linear_nits, peak_comp, w_out);
    let sdr_8 = ((mapped_nits / w_out).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() / 255.0;

    // 3. Displaying that SDR capture at W_out = 604 nits reproduces ~100 nits (NOT ~292 nits!).
    let displayed_nits = w_out * sdr_8.powf(2.2);
    assert!(
        (displayed_nits - input_nits).abs() < 2.5,
        "expected ~100 nits when displayed at W_out=604, got {displayed_nits} nits"
    );
}

#[test]
fn sdr_white_above_display_peak_never_clips_with_peak_comp() {
    let configured_max = 400.0_f32;
    let w_out = 604.0_f32;
    let peak_comp = configured_max.max(w_out);
    let scale = w_out / peak_comp;
    let params = HdrSceneParams {
        peak_comp,
        sdr_white_g22: scale.powf(1.0 / 2.2),
        sdr_to_hdr: [
            [scale, 0.0, 0.0, 0.2627],
            [0.0, scale, 0.0, 0.6780],
            [0.0, 0.0, scale, 0.0593],
        ],
    };

    let white = params.sdr_rgba_to_hdr([1.0, 1.0, 1.0, 1.0]);
    for c in &white[..3] {
        assert!((*c - 1.0).abs() < 1e-5, "SDR white clipped: {white:?}");
    }

    assert_eq!(params.sdr_rgba_to_hdr([0.5, 0.5, 0.5, 0.0]), [0.0; 4]);
}
