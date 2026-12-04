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
        .xrgb2101010(&patches, &mut out);
    assert_eq!(out.map(channels), expected);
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

    let identity = Transform::new(&source, &source, Options::default());
    let signal = [0.101234, 0.423456, 0.745678];
    assert!(identity.is_identity());
    assert_eq!(identity.pixel(signal), signal);
}
