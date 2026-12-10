//! Synthetic RGB display profiles for color benchmarks (port of icc_fixture.py).

/// Display P3 colorants adapted to D50 (ICC PCS), one XYZ per primary.
pub const P3: [[f64; 3]; 3] = [
    [0.5151, 0.2412, -0.0011],
    [0.2920, 0.6922, 0.0419],
    [0.1571, 0.0666, 0.7841],
];

/// Python's `round`: half to even.
fn round_even(value: f64) -> i64 {
    let floor = value.floor();
    let diff = value - floor;

    if diff > 0.5 || (diff == 0.5 && floor % 2.0 != 0.0) {
        floor as i64 + 1
    } else {
        floor as i64
    }
}

fn fixed(values: &[f64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| (round_even(value * 65536.0) as i32).to_be_bytes())
        .collect()
}

/// A minimal RGB display profile with XYZ PCS holding `tags` (signature, bytes).
fn profile(tags: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let offset = 128 + 4 + 12 * tags.len();

    for (signature, data) in tags {
        table.extend(*signature);
        table.extend(((offset + body.len()) as u32).to_be_bytes());
        table.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        body.resize(body.len() + (4 - data.len() % 4) % 4, 0);
    }

    let mut header = vec![0u8; 128];
    header[8] = 4;
    header[12..16].copy_from_slice(b"mntr");
    header[16..20].copy_from_slice(b"RGB ");
    header[20..24].copy_from_slice(b"XYZ ");
    header[36..40].copy_from_slice(b"acsp");
    let mut data = header;
    data.extend(table);
    data.extend(body);
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend(&data[4..]);

    out
}

/// An `A2B0` mft2 table with a 2x2x2 CLUT holding the additive colorant sums.
pub fn lut_profile(colorants: &[[f64; 3]; 3], interaction: f64) -> Vec<u8> {
    let ramp: Vec<u8> = (0..3).flat_map(|_| [0u8, 0, 0xff, 0xff]).collect();
    let mut nodes = Vec::new();

    for red in [0.0, 1.0] {
        for green in [0.0, 1.0] {
            for blue in [0.0, 1.0] {
                let on = [red, green, blue];
                let mut xyz: Vec<f64> = (0..3)
                    .map(|axis| (0..3).map(|c| colorants[c][axis] * on[c]).sum())
                    .collect();

                if red == 1.0 && green == 1.0 && blue == 0.0 {
                    xyz[0] += interaction;
                }

                for value in xyz {
                    let node = round_even(value * 32768.0).max(0) as u16;
                    nodes.extend(node.to_be_bytes());
                }
            }
        }
    }

    let identity = fixed(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let mut table = b"mft2\0\0\0\0".to_vec();
    table.extend([3, 3, 2, 0]);
    table.extend(identity);
    table.extend([0, 2, 0, 2]);
    table.extend(&ramp);
    table.extend(&nodes);
    table.extend(&ramp);

    profile(&[(b"A2B0", table)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_has_the_icc_frame() {
        let bytes = lut_profile(&P3, 0.15);

        assert_eq!(
            u32::from_be_bytes(bytes[0..4].try_into().unwrap()) as usize,
            bytes.len()
        );
        assert_eq!(&bytes[36..40], b"acsp");
        assert_eq!(&bytes[132..136], b"A2B0");
    }

    /// Digest of the profile icc_fixture.py builds for the same arguments.
    #[test]
    fn profile_matches_python_bytes() {
        let digest = crate::stage::report::sha256(&lut_profile(&P3, 0.15));

        assert_eq!(
            digest,
            "439a66953edec56f7491ee78492ce116008c78980595f5b80f98377ea0781050"
        );
    }

    #[test]
    fn rounding_is_half_even() {
        assert_eq!(
            (round_even(0.5), round_even(1.5), round_even(2.5)),
            (0, 2, 2)
        );
        assert_eq!(round_even(-0.5), 0);
    }
}
