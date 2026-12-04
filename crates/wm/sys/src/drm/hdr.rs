//! Linux hdr_output_metadata carrying an HDMI static metadata type 1 payload.
pub const XR30: u32 = u32::from_le_bytes(*b"XR30");

/// PQ, BT.2020 RGB and D65. Luminances are in nits; zero means unknown.
pub fn pq_metadata(
    peak: f64,
    min: f64,
    max_cll: u16,
    max_fall: u16,
) -> Result<[u8; 32], &'static str> {
    if !(0.0..=65535.).contains(&peak)
        || !(0.0..=6.5535).contains(&min)
        || (peak != 0. && min > peak)
    {
        return Err("mastering luminance out of range");
    }
    let mut blob = [0; 32];
    blob[4] = 2; // SMPTE ST 2084
    // Chromaticities in units of 0.00002, minimum luminance in 0.0001 nits.
    let words = [
        35400,
        14600,
        8500,
        39850,
        6550,
        2300,
        15635,
        16450,
        peak.round() as u16,
        (min * 10000.).round() as u16,
        max_cll,
        max_fall,
    ];
    for (dst, word) in blob[6..30].as_chunks_mut::<2>().0.iter_mut().zip(words) {
        *dst = word.to_ne_bytes();
    }
    Ok(blob)
}
