use stilra_color::{
    ColorDescription, IccProfile, Options, Primaries, Transfer, Transform, pq_decode,
};

/// Display P3 colorants adapted to D50.
const P3_D50: [[f32; 3]; 3] = [
    [0.5151, 0.2412, -0.0011],
    [0.2920, 0.6922, 0.0419],
    [0.1571, 0.0666, 0.7841],
];

fn fixed(value: f32) -> [u8; 4] {
    ((value * 65536.).round() as i32).to_be_bytes()
}

/// Matrix profile with `rXYZ`, `gXYZ` and `bXYZ` tags.
fn matrix_profile(colorants: [[f32; 3]; 3]) -> Vec<u8> {
    let mut profile = vec![0; 128];
    profile[16..20].copy_from_slice(b"RGB ");
    profile[20..24].copy_from_slice(b"XYZ ");
    profile[36..40].copy_from_slice(b"acsp");
    profile.extend(3u32.to_be_bytes());

    for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ"].iter().enumerate() {
        profile.extend(*name);
        profile.extend((128 + 4 + 36 + index as u32 * 20).to_be_bytes());
        profile.extend(20u32.to_be_bytes());
    }

    for colorant in colorants {
        profile.extend(b"XYZ \0\0\0\0");

        for value in colorant {
            profile.extend(fixed(value));
        }
    }

    profile
}

#[test]
fn matrix_profile_gives_p3_primaries() {
    let Primaries::Custom([red, green, blue, white]) = IccProfile::parse(&matrix_profile(P3_D50))
        .unwrap()
        .primaries()
    else {
        panic!("custom primaries expected");
    };

    for (got, want) in [red, green, blue, white].iter().zip([
        [0.68, 0.32],
        [0.265, 0.69],
        [0.15, 0.06],
        [0.3127, 0.329],
    ]) {
        assert!(
            (got[0] - want[0]).abs() < 0.003 && (got[1] - want[1]).abs() < 0.003,
            "{got:?}"
        );
    }
}

#[test]
fn display_primaries_reexpress_srgb_red() {
    let display = IccProfile::parse(&matrix_profile(P3_D50))
        .unwrap()
        .primaries();
    let output = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..ColorDescription::default()
    };

    let options = Options {
        display: Some(display),
        ..Options::default()
    };

    let red = Transform::new(&ColorDescription::default(), &output, options)
        .pixel([1., 0., 0.])
        .map(pq_decode);

    // sRGB red in Display P3 linear light, times 203 nits.
    for (got, want) in red.iter().zip([0.8225, 0.0332, 0.0171]) {
        assert!((got - 203. * want).abs() < 2., "{red:?}");
    }
}

#[test]
fn rejects_garbage() {
    assert!(IccProfile::parse(&[]).is_err());
    assert!(IccProfile::parse(&[0; 200]).is_err());
}
