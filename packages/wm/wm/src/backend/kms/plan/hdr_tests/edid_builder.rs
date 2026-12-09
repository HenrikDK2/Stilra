//! Synthetic EDIDs shaped like real monitors: base block, CTA and DisplayID extensions.
//! No vendor serial numbers; the manufacturer is the fictitious `TST`.

pub type Primaries = [[f64; 2]; 4];

pub const SRGB: Primaries = [
    [0.640, 0.330],
    [0.300, 0.600],
    [0.150, 0.060],
    [0.3127, 0.3290],
];
pub const DCI_P3: Primaries = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];

pub fn seal(block: &mut [u8]) {
    let sum = block[..127].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    block[127] = 0u8.wrapping_sub(sum);
}

/// EDID 1.4 base block, digital input, `depth_code` in video-input bits 6:4.
pub fn base(primaries: Primaries, depth_code: u8, extensions: u8) -> Vec<u8> {
    let mut base = vec![0u8; 128];
    base[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    // Manufacturer "TST", product 0x1234, no serial.
    base[8..10].copy_from_slice(&[0x52, 0x74]);
    base[10..12].copy_from_slice(&[0x34, 0x12]);
    base[18] = 1;
    base[19] = 4;
    base[20] = 0x80 | depth_code << 4;

    for (index, value) in primaries.iter().flatten().enumerate() {
        let code = (value * 1024.).round() as u16;
        base[0x1b + index] = (code >> 2) as u8;
        base[0x19 + index / 4] |= ((code & 3) as u8) << (6 - 2 * (index % 4));
    }

    base[126] = extensions;
    seal(&mut base);

    base
}

/// CTA-861 extension holding the data blocks `blocks`.
pub fn cta(blocks: &[u8]) -> Vec<u8> {
    let mut block = vec![0x02, 3, 0, 0];
    block.extend(blocks);
    block[2] = block.len() as u8;
    block.resize(128, 0);
    seal(&mut block);

    block
}

/// Extended-tag data block: `tag` and `body` under a type-7 header.
pub fn extended(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut block = vec![7 << 5 | (body.len() + 1) as u8, tag];
    block.extend(body);

    block
}

/// Colorimetry block with the bitmap `bits` (bit 5 BT2020cYCC, 6 BT2020YCC, 7 BT2020RGB).
pub fn colorimetry(bits: u16) -> Vec<u8> {
    extended(0x05, &bits.to_le_bytes())
}

/// HDR static metadata block; `luminance` is max, max frame-average, min codes (may be empty).
pub fn hdr(eotfs: u8, luminance: &[u8]) -> Vec<u8> {
    extended(0x06, &[&[eotfs, 0x01], luminance].concat())
}

/// CTA-861.3 luminance code to nits.
pub fn nits(code: u8) -> f64 {
    50. * 2f64.powf(f64::from(code) / 32.)
}

/// CTA-861.3 minimum luminance code to nits, relative to `peak`.
pub fn min_nits(peak: f64, code: u8) -> f64 {
    peak * (f64::from(code) / 255.).powi(2) / 100.
}

fn half_float(value: f64) -> u16 {
    let exponent = value.log2().floor() as i32;
    let mantissa = ((value / 2f64.powi(exponent) - 1.) * 1024.).round() as u16;

    ((exponent + 15) as u16) << 10 | mantissa
}

fn point(x: f64, y: f64) -> [u8; 3] {
    let (x, y) = ((x * 4096.).round() as u16, (y * 4096.).round() as u16);

    [
        x as u8,
        (x >> 8) as u8 | ((y & 15) << 4) as u8,
        (y >> 4) as u8,
    ]
}

/// DisplayID 2.0 extension with one display-parameters block: 10 bpc, `primaries`
/// and full-screen, 10 % window and minimum luminance in nits.
pub fn displayid(primaries: Primaries, full: f64, peak: f64, min: f64) -> Vec<u8> {
    let mut payload = vec![0u8; 29];

    for (index, [x, y]) in primaries.iter().enumerate() {
        payload[9 + 3 * index..12 + 3 * index].copy_from_slice(&point(*x, *y));
    }

    for (at, nits) in [(21, full), (23, peak), (25, min)] {
        payload[at..at + 2].copy_from_slice(&half_float(nits).to_le_bytes());
    }

    payload[27] = 3;

    let mut block = vec![0x70, 0x20, 0, 0x0c, 0];
    block.extend([0x21, 0, payload.len() as u8]);
    block.extend(&payload);
    block[2] = (block.len() - 5) as u8;
    let sum = block[1..].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    block.push(0u8.wrapping_sub(sum));
    block.resize(128, 0);
    seal(&mut block);

    block
}

/// Base block followed by `extensions`, with the extension count set.
pub fn edid(primaries: Primaries, depth_code: u8, extensions: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = base(primaries, depth_code, extensions.len() as u8);

    for extension in extensions {
        bytes.extend(extension);
    }

    bytes
}
