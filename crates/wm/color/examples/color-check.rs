use std::{hint::black_box, process::ExitCode, time::Instant};
use wm_color::*;
fn transform(src: ColorDescription, dst: ColorDescription) -> Transform {
    Transform::new(&src, &dst, Options::default())
}

fn check(ok: bool, name: &str, value: impl std::fmt::Display) -> bool {
    println!("{} {name}  {value}", if ok { "PASS" } else { "FAIL" });
    ok
}

fn timed(frame: &[u32], out: &mut [u32], convert: impl Fn(&[u32], &mut [u32])) -> f64 {
    let mut times = [0.; 20];
    for ms in &mut times {
        let start = Instant::now();
        for (src, dst) in frame
            .as_chunks::<5120>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<5120>().0)
        {
            convert(black_box(src), dst)
        }
        black_box(&*out);
        *ms = start.elapsed().as_secs_f64() * 1000.;
    }
    times.sort_by(f64::total_cmp);
    (times[9] + times[10]) / 2.
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn main() -> ExitCode {
    let s = ColorDescription::default();
    let pq = ColorDescription {
        mastering: None,
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            max: 1000.,
            ..s.luminance
        },
    };
    let t = transform(s, pq);
    let w = t.pixel([1.; 3]);
    let code = (w[0] * 1023.).round();
    let mut ok = check(
        w.iter().all(|v| (v - 0.5807).abs() < 0.0001) && code == 594.,
        "203-nit white",
        format_args!("{:.7} / {code}", w[0]),
    );
    for (n, v) in [(0., 0.), (100., 0.5080784), (10000., 1.)] {
        let enc = pq_encode(n);
        let dec = pq_decode(v);
        ok &= check(
            (enc - v).abs() < 0.00001 && (dec - n).abs() < 0.01,
            "PQ nits ↔ signal",
            format_args!("{n} → {enc:.7}, {v:.7} → {dec:.5}"),
        );
    }
    let lin = ColorDescription {
        transfer: Transfer::Linear,
        ..s
    };
    let wide = ColorDescription {
        primaries: Primaries::Bt2020,
        ..lin
    };
    let matrix = transform(lin, wide);
    let inverse = transform(wide, lin);
    let red = matrix.pixel([1., 0., 0.]);
    ok &= check(
        red.iter()
            .zip([0.6274, 0.0691, 0.0164])
            .all(|(a, b)| (a - b).abs() < 0.0001),
        "709 red in linear 2020",
        format_args!("{red:.7?}"),
    );
    let mut matrix_err = 0f32;
    for v in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.2, 0.45, 0.8]] {
        for (a, b) in inverse.pixel(matrix.pixel(v)).into_iter().zip(v) {
            matrix_err = matrix_err.max((a - b).abs());
        }
    }
    ok &= check(matrix_err < 1e-5, "709 ↔ 2020 max linear error", matrix_err);
    let piece = ColorDescription {
        transfer: Transfer::Srgb,
        ..s
    };
    let dark = [16. / 255.; 3];
    let gamma = transform(s, lin).pixel(dark)[0];
    let srgb = transform(piece, lin).pixel(dark)[0];
    ok &= check(
        (gamma - 0.002263).abs() < 1e-5 && (srgb - 0.005182).abs() < 1e-5,
        "code 16 gamma / sRGB",
        format_args!("{gamma:.7} / {srgb:.7}"),
    );
    let hdr = ColorDescription {
        luminance: Luminance {
            max: 4000.,
            ..pq.luminance
        },
        ..pq
    };
    let tone = transform(hdr, pq);
    let knee = 1.5 * pq_encode(1000.) - 0.5 * pq_encode(4000.);
    let slopes =
        [-0.001, 0.001].map(|h| (tone.pixel([knee + h; 3])[0] - tone.pixel([knee; 3])[0]) / h);
    let peak = pq_decode(tone.pixel([pq_encode(4000.); 3])[0]);
    ok &= check(
        (peak - 1000.).abs() < 0.1 && slopes.iter().all(|m| (m - 1.).abs() < 0.02),
        "4000 → 1000 nits; knee slopes",
        format_args!("{peak:.3}, {slopes:.5?}"),
    );
    let mut patches: Vec<u32> = (0..256).map(|i| i * 0x010101).collect();
    for r in (0..256).step_by(5) {
        for g in (0..256).step_by(5) {
            for b in (0..256).step_by(5) {
                patches.push(r << 16 | g << 8 | b);
            }
        }
    }
    let fast = t.sdr_pq_rows().unwrap();
    let rows = t.rows();
    let mut a = vec![0; patches.len()];
    let mut b = a.clone();
    let mut rgb16 = vec![[0; 3]; a.len()];
    fast.xrgb2101010(&patches, &mut a);
    rows.xrgb2101010(&patches, &mut b, Input::Xrgb);
    rows.rgb16(&patches, &mut rgb16, Input::Xrgb);
    let back = transform(
        ColorDescription {
            luminance: Luminance {
                max_cll: Some(203.),
                ..pq.luminance
            },
            ..pq
        },
        s,
    );
    let mut errors = [0u32; 4];
    for (i, p) in patches.iter().enumerate() {
        let rgb = [16, 8, 0].map(|k| ((p >> k) & 255) as f32 / 255.);
        let reference = t.pixel(rgb);
        let result = back.pixel(reference);
        for c in 0..3 {
            let shift = 20 - c * 10;
            let code = (reference[c] * 1023.).round() as u32;
            for (e, v) in errors.iter_mut().zip([
                code.abs_diff((a[i] >> shift) & 1023),
                code.abs_diff((b[i] >> shift) & 1023),
                ((reference[c] * 65535.).round() as u32).abs_diff(rgb16[i][c] as u32),
                ((result[c] * 255.).round() as u32).abs_diff((rgb[c] * 255.).round() as u32),
            ]) {
                *e = (*e).max(v);
            }
        }
    }
    for (label, e) in [
        "SDR fast PQ10",
        "general PQ10",
        "general PQ16",
        "SDR → float PQ → SDR8",
    ]
    .into_iter()
    .zip(errors)
    {
        ok &= check(
            e <= 1,
            label,
            format_args!("max error {e} code(s), {} patches", patches.len()),
        );
    }
    let blend = transform(s, s);
    let mut out = [[0; 3]; 3];
    blend.rows().rgb16(
        &[0, 0x80808080, 0xffffffff],
        &mut out,
        Input::ArgbOver([0.; 3]),
    );
    let expected = ((128f32 / 255.).powf(1. / 2.2) * 65535.).round() as u16;
    ok &= check(
        out[0] == [0; 3]
            && out[1].iter().all(|v| v.abs_diff(expected) <= 1)
            && out[2] == [65535; 3],
        "linear-light white over black",
        format_args!("{:?}", out.map(|p| p[0])),
    );
    let frame: Vec<_> = (0u32..5120 * 1440)
        .map(|i| i.wrapping_mul(2654435761))
        .collect();
    let mut out = vec![0; frame.len()];
    for (label, ms) in [
        (
            "all-SDR",
            timed(&frame, &mut out, |s, d| fast.xrgb2101010(s, d)),
        ),
        (
            "general",
            timed(&frame, &mut out, |s, d| rows.xrgb2101010(s, d, Input::Xrgb)),
        ),
    ] {
        println!("{label} 5120x1440 median of 20: {ms:.3} ms");
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
