use wm_color::{
    ColorDescription, Input, Luminance, MasteringDisplay, Options, Primaries, Transfer, Transform,
};

fn pq(peak: f32) -> ColorDescription {
    let sdr = ColorDescription::default();
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            max: peak,
            ..sdr.luminance
        },
        ..sdr
    }
}

fn channels(pixel: u32) -> [u32; 3] {
    [20, 10, 0].map(|shift| (pixel >> shift) & 1023u32)
}

fn hdr() -> ColorDescription {
    ColorDescription {
        mastering: Some(MasteringDisplay {
            primaries: Primaries::DisplayP3,
            min: 0.,
            max: 1000.,
        }),
        ..pq(4000.)
    }
}

#[test]
fn display_patches() {
    let sdr = ColorDescription::default();
    let dst = pq(600.);
    let transform = Transform::new(&sdr, &dst, Options::default());
    let mut out = [0; 3];
    let patches = [0xff000000, 0xffffffff, 0xffff0000];
    let expected = [[0; 3], [594; 3], [545, 335, 225]];
    transform
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(wm_sys::color::sdr)
        .xrgb2101010(&patches, &mut out);
    assert_eq!(out.map(channels), expected);
    let mut pixels: Vec<_> = (0u32..8193).map(|i| i.wrapping_mul(2654435761)).collect();
    pixels[0..256].fill(0xff224466);
    pixels[512..896].fill(0x80204060);
    pixels[710] ^= 1;
    let mut scalar = vec![0; pixels.len()];
    let mut simd = scalar.clone();
    transform
        .sdr_pq_rows()
        .unwrap()
        .xrgb2101010(&pixels, &mut scalar);
    transform
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(wm_sys::color::sdr)
        .xrgb2101010(&pixels, &mut simd);
    assert_eq!(scalar, simd);
    let single = transform.sdr_pq_rows().unwrap();
    for (p, value) in pixels.iter().zip(&simd) {
        let mut expected = [0];
        single.xrgb2101010(std::slice::from_ref(p), &mut expected);
        assert_eq!(*value, expected[0]);
    }
    let rows = transform.rows();
    rows.xrgb2101010(&patches, &mut out, Input::ArgbOver([0.; 3]));
    assert_eq!(out.map(channels), expected);
    rows.xrgb2101010(&[0x80808080], &mut out[..1], Input::ArgbOver([0.; 3]));
    assert_eq!(channels(out[0]), [522; 3]);

    let source = hdr();
    let tone = Transform::new(&source, &dst, Options::default());
    let ramp: [u32; 256] = std::array::from_fn(|i| (i as u32) * 0x010101);
    let mut codes = [0; 256];
    tone.rows().xrgb2101010(&ramp, &mut codes, Input::Xrgb);
    assert!(codes.windows(2).all(|pair| pair[0] <= pair[1]));
    // An 8-bit PQ code of 192 is just above 1000 nits.
    assert_eq!(channels(codes[192]), [712; 3]);
    assert_eq!(channels(codes[255]), [712; 3]);
    assert!(channels(codes[180])[0] < 712 && channels(codes[180])[0] > 685);

    let fast = tone.rows().with_kernel(wm_sys::color_hdr::hdr);
    let reference = tone.rows();
    for input in [Input::Xrgb, Input::ArgbOver([0., 50., 600.])] {
        fast.xrgb2101010(&pixels, &mut simd, input);
        reference.xrgb2101010(&pixels, &mut scalar, input);
        for (&a, &b) in simd.iter().zip(&scalar) {
            assert!(
                channels(a)
                    .into_iter()
                    .zip(channels(b))
                    .all(|(x, y)| x.abs_diff(y) <= 1),
                "{a:x} {b:x}"
            );
        }
    }

    for rows in [
        tone.rows10(),
        tone.rows10().with_kernel(wm_sys::color_hdr::hdr),
    ] {
        let back = [0., 50., 600.];
        for input in [Input::Xrgb, Input::ArgbOver(back)] {
            rows.xrgb2101010(&pixels, &mut simd, input);
            for (&p, &out) in pixels.iter().zip(&simd) {
                let a = match input {
                    Input::Xrgb => 1.,
                    Input::ArgbOver(_) => (p >> 30) as f32 / 3.,
                };
                let signal =
                    channels(p).map(|c| (c as f32 / 1023. / a.max(f32::MIN_POSITIVE)).min(1.));
                let mapped = tone.pixel(signal);
                for (i, code) in channels(out).into_iter().enumerate() {
                    let light = a * wm_color::pq_decode(mapped[i]) + (1. - a) * back[i];
                    let expected = (wm_color::pq_encode(light) * 1023.).round() as u32;
                    assert!(code.abs_diff(expected) <= 1, "{p:x} {code} {expected}");
                }
            }
        }
    }

    let identity = Transform::new(&source, &source, Options::default());
    let signal = [0.101234, 0.423456, 0.745678];
    assert!(identity.is_identity());
    assert_eq!(identity.pixel(signal), signal);
}

#[test]
#[ignore = "release-mode frame benchmark"]
fn frame_cost() {
    use std::{hint::black_box, time::Instant};

    let dst = pq(600.);
    let sdr = Transform::new(&ColorDescription::default(), &dst, Options::default());
    let compact = sdr.sdr_pq_rows().unwrap();
    let compact = compact.with_kernel(wm_sys::color::sdr);
    let source = hdr();
    let tone = Transform::new(&source, &dst, Options::default());
    let rows = tone.rows().with_kernel(wm_sys::color_hdr::hdr);
    let mut frame: Vec<_> = (0u32..5120 * 1440)
        .map(|i| i.wrapping_mul(2654435761))
        .collect();
    let mut out = vec![0; frame.len()];
    let patches = [0xff00_0000, 0xffff_ffff, 0xffff_0000];
    let mut check = [0; 3];
    compact.xrgb2101010(&patches, &mut check);
    assert_eq!(check.map(channels), [[0; 3], [594; 3], [545, 335, 225]]);

    let mut measure = |label, frame: &[u32], convert: &dyn Fn(&[u32], &mut [u32])| {
        let mut times = [0.; 5];
        for ms in &mut times {
            let start = Instant::now();
            for (s, d) in frame
                .as_chunks::<5120>()
                .0
                .iter()
                .zip(out.as_chunks_mut::<5120>().0)
            {
                convert(black_box(s), d);
            }
            black_box(&out);
            *ms = start.elapsed().as_secs_f64() * 1000.;
        }
        times.sort_by(f64::total_cmp);
        let ms = times[2];
        println!(
            "{label}: {:.2} ns/pixel, {ms:.2} ms/frame",
            ms * 1e6 / frame.len() as f64
        );
    };
    measure("SDR factored LUT", &frame, &|s, d| {
        compact.xrgb2101010(s, d)
    });
    measure("HDR tone map", &frame, &|s, d| {
        rows.xrgb2101010(s, d, Input::Xrgb)
    });
    let ten = tone.rows10().with_kernel(wm_sys::color_hdr::hdr);
    measure("HDR10 tone map", &frame, &|s, d| {
        ten.xrgb2101010(s, d, Input::Xrgb)
    });
    let alpha = Input::ArgbOver([0., 50., 600.]);
    measure("HDR10 ARGB-over", &frame, &|s, d| {
        ten.xrgb2101010(s, d, alpha)
    });
    for pixel in &mut frame {
        let a = *pixel >> 24;
        let [r, g, b] = [16, 8, 0].map(|shift| ((*pixel >> shift) & 255u32) * a / 255);
        *pixel = (a << 24) | (r << 16) | (g << 8) | b;
    }
    let scalar = tone.rows();
    measure("HDR ARGB-over scalar", &frame, &|s, d| {
        scalar.xrgb2101010(s, d, alpha)
    });
    measure("HDR ARGB-over", &frame, &|s, d| {
        rows.xrgb2101010(s, d, alpha)
    });
    for (i, row) in frame.chunks_mut(5120).enumerate() {
        row.fill(0x80402000 | (i as u32 & 127));
    }
    measure("SDR flat rows", &frame, &|s, d| compact.xrgb2101010(s, d));
    measure("HDR ARGB-over flat rows", &frame, &|s, d| {
        rows.xrgb2101010(s, d, alpha)
    });
}

#[test]
#[ignore = "release-mode worker benchmark"]
fn pool_cost() {
    use std::{fs, hint::black_box, time::Instant};

    // Linux exports process-wide user and system time in clock ticks.
    let ticks_per_sec: f64 = std::env::var("WM_BENCH_CLK_TCK").unwrap().parse().unwrap();
    let cpu_ms = || {
        let stat = fs::read_to_string("/proc/self/stat").unwrap();
        let ticks: u64 = stat
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .skip(11)
            .take(2)
            .map(|s| s.parse::<u64>().unwrap())
            .sum();
        ticks as f64 * 1000. / ticks_per_sec
    };
    let dst = pq(600.);
    let sdr = Transform::new(&ColorDescription::default(), &dst, Options::default())
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(wm_sys::color::sdr);
    let tone = Transform::new(&hdr(), &dst, Options::default());
    let hdr = tone.rows().with_kernel(wm_sys::color_hdr::hdr);
    let width = 5120;
    let frame: Vec<_> = (0..width * 1440)
        .map(|i| (i as u32).wrapping_mul(2654435761))
        .collect();
    let mut out = vec![0; frame.len()];
    type Kernel<'a> = &'a (dyn Fn(&[u32], &mut [u32]) + Sync);
    let kernels: [(&str, Kernel<'_>); 2] = [
        ("dense SDR", &|s, d| sdr.xrgb2101010(s, d)),
        ("dense HDR", &|s, d| hdr.xrgb2101010(s, d, Input::Xrgb)),
    ];
    for (name, kernel) in kernels {
        for height in [2, 4, 8, 16, 1440] {
            for threads in [1, 2, 4, 8] {
                if height != 1440 && (name == "dense HDR" || threads > 2) {
                    continue;
                }
                let pool = wm_sys::pool::Pool::new(threads).unwrap();
                let mut run = || {
                    pool.run_rows_mut(&mut out[..width * height], width, 1, |first, band| {
                        for (i, dst) in band.chunks_exact_mut(width).enumerate() {
                            let at = (first + i) * width;
                            kernel(black_box(&frame[at..at + width]), dst);
                        }
                    });
                };
                for _ in 0..4 {
                    run();
                }
                let mut times = [0.; 100];
                let cpu = cpu_ms();
                for ms in &mut times {
                    let start = Instant::now();
                    run();
                    *ms = start.elapsed().as_secs_f64() * 1000.;
                }
                let used = (cpu_ms() - cpu) / times.len() as f64;
                times.sort_by(f64::total_cmp);
                println!(
                    "| {name} | {height} | {threads} | {:.3} | {:.3} | {used:.2} |",
                    times[49], times[98]
                );
            }
        }
    }
}
