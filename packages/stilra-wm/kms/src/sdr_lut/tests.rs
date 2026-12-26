use super::{Caps, TOLERANCE, Tables, tables};
use crate::plan::{gamma, matrix};
use crate::sdr;
use stilra_color::IccProfile;
use wm_settings::config::{ColorTuning, NightLight};

const FULL: Caps = Caps {
    gamma: 4096,
    degamma: Some(4096),
    ctm: true,
};

/// sRGB colorants adapted to D50, as profiles of sRGB-like displays carry them.
const SRGB_D50: [[f32; 3]; 3] = [
    [0.4361, 0.2225, 0.0139],
    [0.3851, 0.7169, 0.0971],
    [0.1431, 0.0606, 0.7141],
];

/// Display-P3-like colorants adapted to D50.
const WIDE_D50: [[f32; 3]; 3] = [
    [0.5151, 0.2412, -0.0011],
    [0.2920, 0.6922, 0.0419],
    [0.1571, 0.0666, 0.7841],
];

fn tuning(brightness: u8, kelvin: Option<u16>) -> ColorTuning {
    ColorTuning {
        brightness,
        night: kelvin.map(|kelvin| NightLight {
            kelvin,
            schedule: None,
            location: None,
            fade: std::time::Duration::ZERO,
        }),
        ..ColorTuning::default()
    }
}

fn fixed(value: f32) -> [u8; 4] {
    ((value * 65536.).round() as i32).to_be_bytes()
}

/// Matrix profile with `rXYZ`, `gXYZ`, `bXYZ` and a D50 `wtpt`.
fn matrix_profile(colorants: [[f32; 3]; 3]) -> IccProfile {
    let mut bytes = vec![0; 128];
    bytes[16..20].copy_from_slice(b"RGB ");
    bytes[20..24].copy_from_slice(b"XYZ ");
    bytes[36..40].copy_from_slice(b"acsp");
    bytes.extend(4u32.to_be_bytes());

    for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ", b"wtpt"].iter().enumerate() {
        bytes.extend(*name);
        bytes.extend((128 + 4 + 48 + index as u32 * 20).to_be_bytes());
        bytes.extend(20u32.to_be_bytes());
    }

    for colorant in colorants.into_iter().chain([[0.9642, 1.0, 0.8249]]) {
        bytes.extend(b"XYZ \0\0\0\0");

        for value in colorant {
            bytes.extend(fixed(value));
        }
    }

    IccProfile::parse(&bytes).expect("matrix profile")
}

/// Shown 8-bit code of every gray code against the software stage's own 8-bit table
/// (the shader's per-channel LUT), BGRA order as the stage keeps it.
fn worst_against_software(tables: &Tables, tuning: &ColorTuning, kelvin: Option<f32>) -> f32 {
    let codes = sdr::transform(tuning, kelvin, &None)
        .rows()
        .opaque_sdr_lut()
        .expect("per-channel tuning");

    (0..=255usize)
        .map(|code| {
            let shown = tables.pixel([code as f32 / 255.; 3]);

            (0..3)
                .map(|c| (shown[c] * 255. - f32::from(codes[code][2 - c])).abs())
                .fold(0., f32::max)
        })
        .fold(0., f32::max)
}

#[test]
fn night_light_and_brightness_match_the_shader_on_common_table_sizes() {
    for size in [256, 1024, 4096] {
        let caps = Caps {
            gamma: size,
            degamma: None,
            ctm: false,
        };

        for (brightness, kelvin) in [(100, Some(3400)), (60, None), (40, Some(2700))] {
            let tuning = tuning(brightness, kelvin);
            let shown = kelvin.map(f32::from);
            let tables = tables(&tuning, shown, &None, caps)
                .unwrap_or_else(|| panic!("{size} {brightness} {kelvin:?} needs no shader"));

            assert!(tables.degamma.is_none() && tables.ctm.is_none());
            // The shader rounds to 8 bits; the table keeps 16.
            let worst = worst_against_software(&tables, &tuning, shown);
            assert!(
                worst <= TOLERANCE + 0.5,
                "{size} {brightness} {kelvin:?}: {worst}"
            );
        }
    }
}

#[test]
fn fade_steps_change_only_the_gamma_table() {
    let tuning = tuning(100, Some(2700));
    let warm = tables(&tuning, Some(2700.), &None, FULL).expect("warm");
    let step = tables(&tuning, Some(5600.), &None, FULL).expect("fade step");

    assert_eq!(warm.gamma.entries.len(), step.gamma.entries.len());
    assert_ne!(warm.gamma.entries, step.gamma.entries);
    assert!(step.degamma.is_none() && step.ctm.is_none());
}

#[test]
fn profiles_whose_gamut_mapping_mixes_channels_keep_the_shader() {
    // Even sRGB-like colorants leave saturated colors a hair outside the gamut: the
    // shader compresses them, which neither a per-channel table nor a matrix can.
    for colorants in [SRGB_D50, WIDE_D50] {
        let profile = Some(matrix_profile(colorants));

        for caps in [
            FULL,
            Caps {
                degamma: None,
                ctm: false,
                ..FULL
            },
        ] {
            assert!(tables(&tuning(80, Some(4000)), Some(4000.), &profile, caps).is_none());
        }
    }
}

#[test]
fn matrix_tables_emulate_degamma_matrix_and_gamma() {
    let swap = [[0., 1., 0.], [1., 0., 0.], [0., 0., -0.5]];
    let tables = Tables {
        gamma: gamma::table(1024, |light| [light; 3]),
        degamma: Some(gamma::table(4096, |signal| [signal; 3])),
        ctm: matrix::encode(swap),
    };
    let reference = |rgb: [f32; 3]| [rgb[1], rgb[0], 0.];

    assert!(tables.error(reference) <= 0.01);
    assert_eq!(matrix::decode(&tables.ctm.expect("matrix")), swap);
    let bytes = tables.ctm_bytes().expect("matrix bytes");
    assert_eq!(bytes.len(), 72);
    assert_eq!(bytes[8..16], (1u64 << 32).to_ne_bytes());
    assert_eq!(bytes[64..], ((1u64 << 63) | (1 << 31)).to_ne_bytes());
    assert_eq!(
        tables.degamma_bytes().map(|bytes| bytes.len()),
        Some(4096 * 8)
    );
    assert_eq!(tables.gamma_bytes().len(), 1024 * 8);
}

#[test]
fn blob_layout_is_drm_color_lut() {
    let tables = tables(&tuning(50, None), None, &None, FULL).expect("dimmed");
    let bytes = tables.gamma_bytes();
    let last = tables.gamma.entries[4095];

    assert_eq!(bytes.len(), 4096 * 8);
    assert_eq!(bytes[..8], [0; 8]);
    assert_eq!(bytes[4095 * 8..4095 * 8 + 2], last[0].to_ne_bytes());
    assert_eq!(bytes[4095 * 8 + 6..], [0, 0]);
}

#[test]
fn a_table_too_small_for_the_curve_fails_the_check() {
    let curve = |size| Tables {
        gamma: gamma::table(size, |level| [level.sqrt(); 3]),
        degamma: None,
        ctm: None,
    };
    let reference = |rgb: [f32; 3]| rgb.map(f32::sqrt);

    assert!(curve(2).error(reference) > TOLERANCE);
    assert!(curve(4096).error(reference) <= TOLERANCE);
}
