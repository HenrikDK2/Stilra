//! Fixed Display P3 profile shared by the color benchmarks (port of icc_fixture.py).

/// Display P3 colorants adapted to D50 (ICC PCS), one XYZ per primary.
const P3: [[f64; 3]; 3] = [
    [0.5151, 0.2412, -0.0011],
    [0.2920, 0.6922, 0.0419],
    [0.1571, 0.0666, 0.7841],
];

fn fixed(values: &[f64]) -> Vec<u8> {
    let encode = |v: &f64| ((v * 65536.0).round_ties_even() as i32).to_be_bytes();

    values.iter().flat_map(encode).collect()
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

/// A 2x2x2 `A2B0` LUT with the benchmark's fixed 0.15 red/green interaction.
pub fn display_p3_profile() -> Vec<u8> {
    let ramp: Vec<u8> = [0u16, 65535]
        .repeat(3)
        .iter()
        .flat_map(|v| v.to_be_bytes())
        .collect();
    let mut nodes = Vec::new();

    for index in 0..8usize {
        let on = [index >> 2 & 1, index >> 1 & 1, index & 1];
        let mut xyz = [0.0; 3];

        for (axis, value) in xyz.iter_mut().enumerate() {
            *value = (0..3).map(|c| P3[c][axis] * on[c] as f64).sum();
        }

        if on[0] == 1 && on[1] == 1 && on[2] == 0 {
            xyz[0] += 0.15;
        }

        for value in xyz {
            let node = (value * 32768.0).round_ties_even().max(0.0) as u16;
            nodes.extend(node.to_be_bytes());
        }
    }

    let identity = fixed(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let mut table = b"mft2\0\0\0\0".to_vec();
    table.extend([3, 3, 2, 0]);
    table.extend(identity);
    table.extend([0, 2, 0, 2]);
    table.extend(&ramp);
    table.extend(nodes);
    table.extend(&ramp);

    profile(&[(b"A2B0", table)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_has_the_icc_frame() {
        let bytes = display_p3_profile();

        assert_eq!(bytes.len(), 268);
        assert_eq!(
            u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize,
            bytes.len()
        );
        assert_eq!(&bytes[36..40], b"acsp");
        assert_eq!(&bytes[132..136], b"A2B0");
    }

    /// Digest of the profile icc_fixture.py builds for the same arguments.
    #[test]
    fn profile_matches_python_bytes() {
        let digest = crate::stage::report::sha256(&display_p3_profile());

        assert_eq!(
            digest,
            "439a66953edec56f7491ee78492ce116008c78980595f5b80f98377ea0781050"
        );
    }
}
