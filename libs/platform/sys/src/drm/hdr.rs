//! Linux hdr_output_metadata carrying an HDMI static metadata type 1 payload.

/// drm/drm_fourcc.h `DRM_FORMAT_XRGB2101010`.
pub const XR30: u32 = u32::from_le_bytes(*b"XR30");

/// Size of drm/drm_mode.h struct hdr_output_metadata, including tail padding.
const HDR_OUTPUT_METADATA_SIZE: usize = 32;

// Byte offsets in struct hdr_output_metadata. `metadata_type` at offset 0 stays
// HDMI_STATIC_METADATA_TYPE1 (0); the hdr_metadata_infoframe starts at offset 4.
const INFOFRAME_EOTF: usize = 4;
const INFOFRAME_PRIMARIES_START: usize = 6;
const INFOFRAME_FIELDS_END: usize = 30;

/// CTA-861-G EOTF code for SMPTE ST 2084 (PQ).
const HDMI_EOTF_SMPTE_ST2084: u8 = 2;

// BT.2020 primaries and D65 white point as (x, y) in units of 0.00002.
const BT2020_RED: [u16; 2] = [35400, 14600];
const BT2020_GREEN: [u16; 2] = [8500, 39850];
const BT2020_BLUE: [u16; 2] = [6550, 2300];
const D65_WHITE: [u16; 2] = [15635, 16450];

/// Largest mastering luminances the 16-bit infoframe fields can carry, in nits.
const MAX_PEAK_NITS: f64 = 65535.;
const MAX_MIN_NITS: f64 = 6.5535;

/// Minimum mastering luminance unit: 0.0001 nits.
const MIN_LUMINANCE_UNITS_PER_NIT: f64 = 10000.;

/// PQ, BT.2020 RGB and D65. Luminances are in nits; zero means unknown.
pub fn pq_metadata(
    peak: f64,
    min: f64,
    max_cll: u16,
    max_fall: u16,
) -> Result<[u8; HDR_OUTPUT_METADATA_SIZE], &'static str> {
    if !(0.0..=MAX_PEAK_NITS).contains(&peak)
        || !(0.0..=MAX_MIN_NITS).contains(&min)
        || (peak != 0. && min > peak)
    {
        return Err("mastering luminance out of range");
    }

    let mut blob = [0; HDR_OUTPUT_METADATA_SIZE];
    blob[INFOFRAME_EOTF] = HDMI_EOTF_SMPTE_ST2084;

    // The 16-bit infoframe fields after `eotf` and `metadata_type`, in struct order.
    let words = [
        BT2020_RED[0],
        BT2020_RED[1],
        BT2020_GREEN[0],
        BT2020_GREEN[1],
        BT2020_BLUE[0],
        BT2020_BLUE[1],
        D65_WHITE[0],
        D65_WHITE[1],
        peak.round() as u16,
        (min * MIN_LUMINANCE_UNITS_PER_NIT).round() as u16,
        max_cll,
        max_fall,
    ];
    let fields = &mut blob[INFOFRAME_PRIMARIES_START..INFOFRAME_FIELDS_END];

    for (destination, word) in fields.as_chunks_mut::<2>().0.iter_mut().zip(words) {
        *destination = word.to_ne_bytes();
    }

    Ok(blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(blob: &[u8], offset: usize) -> u16 {
        u16::from_ne_bytes([blob[offset], blob[offset + 1]])
    }

    #[test]
    fn layout_matches_struct_hdr_output_metadata() {
        let blob = pq_metadata(1000., 0.005, 1000, 400).unwrap();
        assert_eq!(blob.len(), 32);
        assert_eq!(blob[..4], [0; 4], "metadata_type: static type 1");
        assert_eq!(blob[4], 2, "eotf: SMPTE ST 2084");
        assert_eq!(blob[5], 0, "infoframe metadata_type: type 1");
        assert_eq!(word(&blob, 6), 35400, "red x");
        assert_eq!(word(&blob, 16), 2300, "blue y");
        assert_eq!(word(&blob, 18), 15635, "white x");
        assert_eq!(word(&blob, 20), 16450, "white y");
        assert_eq!(word(&blob, 22), 1000, "max mastering luminance, nits");
        assert_eq!(word(&blob, 24), 50, "min mastering luminance, 0.0001 nits");
        assert_eq!(word(&blob, 26), 1000, "MaxCLL");
        assert_eq!(word(&blob, 28), 400, "MaxFALL");
        assert_eq!(blob[30..], [0; 2], "tail padding");
    }

    #[test]
    fn unknown_and_boundary_luminance() {
        let unknown = pq_metadata(0., 0., 0, 0).unwrap();
        assert_eq!(word(&unknown, 22), 0);
        assert_eq!(word(&unknown, 24), 0);
        let max = pq_metadata(65535., 6.5535, 0, 0).unwrap();
        assert_eq!((word(&max, 22), word(&max, 24)), (65535, 65535));
    }

    #[test]
    fn rejects_out_of_range_luminance() {
        assert!(pq_metadata(65536., 0., 0, 0).is_err());
        assert!(pq_metadata(-1., 0., 0, 0).is_err());
        assert!(pq_metadata(1000., 6.6, 0, 0).is_err());
        assert!(pq_metadata(100., 200., 0, 0).is_err(), "min above peak");
        assert!(pq_metadata(f64::NAN, 0., 0, 0).is_err());
    }
}
