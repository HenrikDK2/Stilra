//! Device-free encoding of SDR CRTC color properties.

use super::{Options, gamma};
use crate::sdr::{self as sdr_output, read_profile};
use std::fmt::Write as _;
use stilra_sys_display::drm::{Properties, Property};

const MAX_LUT_SIZE: u64 = 65_536;
const S31_32_SCALE: f64 = 4_294_967_296.;
const SIGN: u64 = 1 << 63;

pub fn print(props: &Properties, opts: &Options, hdr: bool) {
    if hdr {
        return;
    }

    let profile = read_profile(&opts.tuning);
    let gamma_size = size(props, "GAMMA_LUT_SIZE");
    let mixes = gamma::mixes_channels(&opts.tuning, &profile);

    if let Some(lut) = blob(props, "GAMMA_LUT") {
        if mixes {
            if let Some(size) = gamma_size {
                print_split(props, opts, &profile, size, lut.id);
            }
        } else if let Some(plan) =
            gamma_size.and_then(|size| gamma::plan(&opts.tuning, &profile, size))
        {
            plan.print(lut.id);
        } else if gamma_size.is_some() {
            println!("GAMMA_LUT unused: software stage or neutral");
        }
    }

    for key in ["CTM", "DEGAMMA_LUT", "GAMMA_LUT"] {
        if let Some(property) = props.get(key) {
            println!("restore: {key} id={} value={}", property.id, property.value);
        }
    }
}

pub(crate) fn size(props: &Properties, key: &str) -> Option<u32> {
    let count = props.get(key)?.value;

    (2..=MAX_LUT_SIZE).contains(&count).then_some(count as u32)
}

pub(crate) fn blob<'a>(props: &'a Properties, key: &str) -> Option<&'a Property> {
    props
        .get(key)
        .filter(|property| property.id != 0 && property.kind() == "blob")
}

fn print_split(
    props: &Properties,
    opts: &Options,
    profile: &Option<stilra_color::IccProfile>,
    gamma_size: u32,
    gamma_id: u32,
) {
    let transform = sdr_output::transform(&opts.tuning, gamma::temperature(&opts.tuning), profile);
    let words = encode(transform.linear_matrix());

    let (Some(ctm), Some(degamma), Some(degamma_size), Some(words)) = (
        blob(props, "CTM"),
        blob(props, "DEGAMMA_LUT"),
        size(props, "DEGAMMA_LUT_SIZE"),
        words,
    ) else {
        println!("GAMMA_LUT unused: software stage or neutral");
        return;
    };

    if profile
        .as_ref()
        .is_some_and(stilra_color::IccProfile::has_lut)
    {
        println!("GAMMA_LUT unused: software stage or neutral");
        return;
    }

    // DRM payloads use native-endian u64 CTM entries and u16 RGB + reserved.
    print!("CTM id={} bytes=72 words=", ctm.id);

    for (index, word) in words.iter().enumerate() {
        print!("{}{word:016x}", if index == 0 { "" } else { "," });
    }

    println!();
    let table = gamma::table(degamma_size, |signal| [signal.powf(2.2); 3]);
    table.print_property("DEGAMMA_LUT", degamma.id);
    let mut blob = String::with_capacity(table.entries.len() * 16);

    for entry in &table.entries {
        for value in entry.iter().copied().chain([0]) {
            for byte in value.to_ne_bytes() {
                write!(blob, "{byte:02x}").expect("write to string");
            }
        }
    }

    println!("DEGAMMA_LUT blob={blob}");
    gamma::linear_output(&opts.tuning, profile, gamma_size).print(gamma_id);
}

pub(crate) fn encode(matrix: [[f32; 3]; 3]) -> Option<[u64; 9]> {
    let mut words = [0; 9];

    for (word, coefficient) in words.iter_mut().zip(matrix.into_iter().flatten()) {
        let magnitude = (f64::from(coefficient).abs() * S31_32_SCALE).round();

        if !magnitude.is_finite() || magnitude >= SIGN as f64 {
            return None;
        }

        *word = magnitude as u64;

        if *word != 0 && coefficient.is_sign_negative() {
            *word |= SIGN;
        }
    }

    Some(words)
}

/// The coefficients of [`encode`]d words.
pub(crate) fn decode(words: &[u64; 9]) -> [[f32; 3]; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let word = words[row * 3 + column];
            let magnitude = (word & !SIGN) as f64 / S31_32_SCALE;

            (if word & SIGN == 0 {
                magnitude
            } else {
                -magnitude
            }) as f32
        })
    })
}
