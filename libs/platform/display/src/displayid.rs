//! DisplayID 1.3 and 2.0 extension decoding.
use super::*;

const SOURCE: Source = Source::DisplayId;

// Section header after the extension tag:
// version, payload length, product type, extension count.
const SECTION_LENGTH: usize = 2;
const SECTION_DATA_START: usize = 5;
const CHECKSUM_OFFSET: usize = 127;

/// Data block header: tag, revision, payload length.
const BLOCK_HEADER_LEN: usize = 3;

// Data block tags. 0x0_ are DisplayID 1.3, 0x2_ are DisplayID 2.0, and 0x81
// (embedded CTA data blocks) exists in both.
const DISPLAY_PARAMETERS_V1: u8 = 0x01;
const COLOR_CHARACTERISTICS: u8 = 0x02;
const TYPE_I_TIMING: u8 = 0x03;
const DISPLAY_PARAMETERS_V2: u8 = 0x21;
const TYPE_VII_TIMING: u8 = 0x22;
const DYNAMIC_TIMING_RANGE: u8 = 0x25;
const ADAPTIVE_SYNC: u8 = 0x2b;
const CTA_DATA_BLOCKS: u8 = 0x81;

/// Panel luminance from DisplayID 2.0 display parameters.
#[derive(Clone, Debug)]
pub struct Luminance {
    /// Maximum luminance with the full screen lit.
    pub full_nits: Option<f64>,
    /// Maximum luminance with 10% of the screen lit.
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
}

/// Dynamic video timing range limits.
#[derive(Clone, Debug)]
pub struct DynamicRange {
    pub min_hz: u8,
    pub max_hz: u16,
    /// Refresh rate changes without a visible glitch, so it qualifies as VRR.
    pub seamless: bool,
}

/// Decodes the DisplayID section of an extension block: a checksummed run of
/// data blocks, padded with zeros.
pub(super) fn parse(
    capabilities: &mut Capabilities,
    block: &[u8; EDID_BLOCK_LEN],
) -> Result<(), Error> {
    let section_end = SECTION_DATA_START + usize::from(block[SECTION_LENGTH]);

    if section_end >= CHECKSUM_OFFSET {
        return Err("invalid DisplayID section length");
    }

    // The section checksum byte sits right after the section data.
    if !checksum(&block[1..=section_end]) {
        return Err("invalid DisplayID section checksum");
    }

    let mut data = &block[SECTION_DATA_START..section_end];

    while !data.is_empty() {
        if data.iter().all(|byte| *byte == 0) {
            break;
        }

        let (header, rest) = data
            .split_at_checked(BLOCK_HEADER_LEN)
            .ok_or("short DisplayID block header")?;
        let [tag, revision, length] = [header[0], header[1], header[2]];
        let (payload, next) = rest
            .split_at_checked(usize::from(length))
            .ok_or("short DisplayID block")?;

        data_block(capabilities, tag, revision, payload)?;
        data = next;
    }

    Ok(())
}

fn data_block(
    capabilities: &mut Capabilities,
    tag: u8,
    revision: u8,
    payload: &[u8],
) -> Result<(), Error> {
    match tag {
        DISPLAY_PARAMETERS_V1 => display_parameters_v1(capabilities, payload)?,
        DISPLAY_PARAMETERS_V2 => display_parameters_v2(capabilities, payload, revision)?,
        COLOR_CHARACTERISTICS => color_characteristics(capabilities, payload, revision)?,
        TYPE_I_TIMING | TYPE_VII_TIMING => timings(capabilities, tag, revision, payload)?,
        DYNAMIC_TIMING_RANGE => dynamic_timing_range(capabilities, payload, revision)?,
        ADAPTIVE_SYNC => adaptive_sync(capabilities, payload, revision)?,
        CTA_DATA_BLOCKS => cta::collection(capabilities, payload)?,
        _ => capabilities.unsupported.push(SOURCE.field(tag)),
    }

    Ok(())
}

/// Extra bytes per descriptor in bits 6:4 of some block revisions.
fn extra_descriptor_bytes(revision: u8) -> usize {
    usize::from(revision >> 4 & 7)
}

/// Block revision number in bits 2:0 of the revision byte.
fn block_revision(revision: u8) -> u8 {
    revision & 7
}

// Display parameters payload, shared by both versions: image size at 0 and 2.
const IMAGE_WIDTH: usize = 0;
const IMAGE_HEIGHT: usize = 2;
const PARAMETERS_V1_LEN: usize = 12;
const PARAMETERS_V1_COLOR_DEPTH: usize = 11;
const PARAMETERS_V2_LEN: usize = 29;
const PARAMETERS_V2_FLAGS: usize = 8;
const PARAMETERS_V2_PRIMARIES: usize = 9;
const PARAMETERS_V2_FULL_LUMINANCE: usize = 21;
const PARAMETERS_V2_PEAK_LUMINANCE: usize = 23;
const PARAMETERS_V2_MIN_LUMINANCE: usize = 25;
const PARAMETERS_V2_COLOR_DEPTH: usize = 27;

/// Revision bit 7 of version 2 display parameters: image size in 1 mm, not 0.1 mm.
const IMAGE_SIZE_IN_MM: u8 = 0x80;

/// Parameter flag bit 6: primaries are CIE 1976 u'v', not CIE 1931 xy.
const PRIMARIES_IN_UV: u8 = 0x40;

/// Version 2 color depth codes 1..=5, by index. Zero is "not reported".
const BITS_PER_COLOR: [u8; 6] = [0, 6, 8, 10, 12, 16];

/// Records the image size, scaled from its units to mm. Zero means "not reported".
fn image_size(capabilities: &mut Capabilities, payload: &[u8], mm_per_unit: f64) {
    let width = le(payload, IMAGE_WIDTH);
    let height = le(payload, IMAGE_HEIGHT);

    if width != 0 && height != 0 {
        let size = [
            f64::from(width) * mm_per_unit,
            f64::from(height) * mm_per_unit,
        ];
        capabilities.size_mm = Some(SOURCE.field(size))
    }
}

fn display_parameters_v1(capabilities: &mut Capabilities, payload: &[u8]) -> Result<(), Error> {
    if payload.len() != PARAMETERS_V1_LEN {
        return Err("invalid DisplayID parameters length");
    }

    image_size(capabilities, payload, 0.1);

    let depth_code = payload[PARAMETERS_V1_COLOR_DEPTH] >> 4;
    capabilities.max_bpc = Some(SOURCE.field(1 + depth_code));

    Ok(())
}

fn display_parameters_v2(
    capabilities: &mut Capabilities,
    payload: &[u8],
    revision: u8,
) -> Result<(), Error> {
    if payload.len() != PARAMETERS_V2_LEN {
        return Err("invalid DisplayID parameters length");
    }

    let mm_per_unit = if revision & IMAGE_SIZE_IN_MM != 0 {
        1.
    } else {
        0.1
    };
    image_size(capabilities, payload, mm_per_unit);

    let in_uv = payload[PARAMETERS_V2_FLAGS] & PRIMARIES_IN_UV != 0;
    capabilities.primaries = Some(SOURCE.field(primaries(payload, PARAMETERS_V2_PRIMARIES, in_uv)));

    let luminance = Luminance {
        full_nits: half_float(le(payload, PARAMETERS_V2_FULL_LUMINANCE)),
        peak_nits: half_float(le(payload, PARAMETERS_V2_PEAK_LUMINANCE)),
        min_nits: half_float(le(payload, PARAMETERS_V2_MIN_LUMINANCE)),
    };

    capabilities.displayid_luminance = Some(SOURCE.field(luminance));

    let depth_code = usize::from(payload[PARAMETERS_V2_COLOR_DEPTH] & 7);

    if let Some(&depth) = BITS_PER_COLOR.get(depth_code).filter(|depth| **depth != 0) {
        capabilities.max_bpc = Some(SOURCE.field(depth))
    }

    Ok(())
}

/// Unsigned IEEE 754 half float. Infinity and NaN give `None`.
fn half_float(bits: u16) -> Option<f64> {
    let mantissa = f64::from(bits & 1023);
    let exponent = i32::from(bits >> 10);

    match exponent {
        0 => Some(mantissa * 2f64.powi(-24)),
        1..=30 => Some((1024. + mantissa) * 2f64.powi(exponent - 25)),
        _ => None,
    }
}

/// Four consecutive 3-byte chromaticity points starting at `offset`.
fn primaries(payload: &[u8], offset: usize, in_uv: bool) -> Primaries {
    std::array::from_fn(|point| chromaticity(payload, offset + 3 * point, in_uv))
}

/// One point: two 12-bit fractions packed in three bytes, x low.
fn chromaticity(payload: &[u8], offset: usize, in_uv: bool) -> Xy {
    let first = f64::from(le(payload, offset) & 4095) / 4096.;
    let second = f64::from(le(payload, offset + 1) >> 4) / 4096.;

    if in_uv {
        uv_to_xy(first, second)
    } else {
        [first, second]
    }
}

/// CIE 1976 u'v' to CIE 1931 xy.
fn uv_to_xy(u_prime: f64, v_prime: f64) -> Xy {
    let denominator = 6. * u_prime - 16. * v_prime + 12.;

    [9. * u_prime / denominator, 4. * v_prime / denominator]
}

/// Revision bit 7 of color characteristics: points are u'v', not xy.
const CHARACTERISTICS_IN_UV: u8 = 0x80;

/// DisplayID 1.3 color characteristics: a count byte, then 3-byte points.
/// Only three primaries followed by a white point give a full gamut.
fn color_characteristics(
    capabilities: &mut Capabilities,
    payload: &[u8],
    revision: u8,
) -> Result<(), Error> {
    let &counts = payload.first().ok_or("short color characteristics")?;
    let primary_count = usize::from(counts >> 4 & 7);
    let white_count = usize::from(counts & 15);

    let required = 1 + usize::from(primary_count == 0) + 3 * (primary_count + white_count);

    if payload.len() < required {
        return Err("short DisplayID chromaticity list");
    }

    if primary_count == 3 && white_count > 0 {
        let in_uv = revision & CHARACTERISTICS_IN_UV != 0;
        capabilities.primaries = Some(SOURCE.field(primaries(payload, 1, in_uv)))
    }

    Ok(())
}

// Type I (DisplayID 1.3) and type VII (DisplayID 2.0) detailed timing descriptor.
const TIMING_DESCRIPTOR_LEN: usize = 20;
const TIMING_OPTIONS: usize = 3;
const TIMING_PREFERRED: u8 = 0x80;
const TIMING_INTERLACED: u8 = 0x10;
const TIMING_WIDTH: usize = 4;
const TIMING_HBLANK: usize = 6;
const TIMING_HEIGHT: usize = 12;
const TIMING_VBLANK: usize = 14;

fn timings(
    capabilities: &mut Capabilities,
    tag: u8,
    revision: u8,
    payload: &[u8],
) -> Result<(), Error> {
    let extra_bytes = if tag == TYPE_VII_TIMING {
        extra_descriptor_bytes(revision)
    } else {
        0
    };
    let descriptor_len = TIMING_DESCRIPTOR_LEN + extra_bytes;

    if !payload.len().is_multiple_of(descriptor_len) {
        return Err("short DisplayID timing");
    }

    // Type I clocks count 10 kHz units, type VII clocks count kHz.
    let khz_per_unit = if tag == TYPE_I_TIMING { 10 } else { 1 };
    // Preferred flags are honored only in block revisions 0 and 1.
    let preferred_allowed = block_revision(revision) < 2;

    for descriptor in payload.chunks_exact(descriptor_len) {
        let preferred = preferred_allowed && descriptor[TIMING_OPTIONS] & TIMING_PREFERRED != 0;
        let timing = timing_descriptor(descriptor, khz_per_unit);
        capabilities.add_mode(timing, SOURCE, preferred)
    }

    Ok(())
}

/// All fields store value minus one: a 3-byte clock, then 2-byte sizes.
fn timing_descriptor(descriptor: &[u8], khz_per_unit: u32) -> Timing {
    let field = |offset| u32::from(le(descriptor, offset)) + 1;
    let clock = 1 + u32::from_le_bytes([descriptor[0], descriptor[1], descriptor[2], 0]);

    Timing {
        width: field(TIMING_WIDTH),
        height: field(TIMING_HEIGHT),
        hblank: field(TIMING_HBLANK),
        vblank: field(TIMING_VBLANK),
        clock_khz: clock * khz_per_unit,
        interlaced: descriptor[TIMING_OPTIONS] & TIMING_INTERLACED != 0,
    }
}

// Dynamic video timing range limits payload.
const DYNAMIC_RANGE_LEN: usize = 9;
const DYNAMIC_MIN_HZ: usize = 6;
const DYNAMIC_MAX_HZ_LOW: usize = 7;
const DYNAMIC_FLAGS: usize = 8;
const DYNAMIC_SEAMLESS: u8 = 0x80;

fn dynamic_timing_range(
    capabilities: &mut Capabilities,
    payload: &[u8],
    revision: u8,
) -> Result<(), Error> {
    if payload.len() != DYNAMIC_RANGE_LEN {
        return Err("invalid dynamic timing range length");
    }

    let flags = payload[DYNAMIC_FLAGS];

    // Revision 1 adds two high bits of the maximum in the flags byte.
    let max_high = if block_revision(revision) != 0 {
        u16::from(flags & 3) * 256
    } else {
        0
    };

    let min_hz = payload[DYNAMIC_MIN_HZ];
    let max_hz = u16::from(payload[DYNAMIC_MAX_HZ_LOW]) + max_high;
    let seamless = flags & DYNAMIC_SEAMLESS != 0;

    capabilities.dynamic_range = Some(SOURCE.field(DynamicRange {
        min_hz,
        max_hz,
        seamless,
    }));

    if seamless {
        capabilities.range(SOURCE, VrrKind::DynamicTiming, min_hz, max_hz)?
    }

    Ok(())
}

// Adaptive sync descriptor.
const ADAPTIVE_SYNC_DESCRIPTOR_LEN: usize = 6;
const ADAPTIVE_SYNC_FLAGS: usize = 0;
const ADAPTIVE_SYNC_MIN_HZ: usize = 2;
const ADAPTIVE_SYNC_MAX_HZ_LOW: usize = 3;
const ADAPTIVE_SYNC_MAX_HZ_HIGH: usize = 4;

/// Flags bits 3:2 value 1: the range applies to the panel's native timing.
const ADAPTIVE_SYNC_NATIVE_RANGE: u8 = 1;

fn adaptive_sync(
    capabilities: &mut Capabilities,
    payload: &[u8],
    revision: u8,
) -> Result<(), Error> {
    let descriptor_len = ADAPTIVE_SYNC_DESCRIPTOR_LEN + extra_descriptor_bytes(revision);

    if !payload.len().is_multiple_of(descriptor_len) {
        return Err("short adaptive sync descriptor");
    }

    for descriptor in payload.chunks_exact(descriptor_len) {
        if descriptor[ADAPTIVE_SYNC_FLAGS] >> 2 & 3 != ADAPTIVE_SYNC_NATIVE_RANGE {
            continue;
        }

        // The maximum stores value minus one in 10 bits.
        let max_low = u16::from(descriptor[ADAPTIVE_SYNC_MAX_HZ_LOW]);
        let max_high = u16::from(descriptor[ADAPTIVE_SYNC_MAX_HZ_HIGH] & 3) * 256;
        let min_hz = descriptor[ADAPTIVE_SYNC_MIN_HZ];

        capabilities.range(
            SOURCE,
            VrrKind::AdaptiveSync,
            min_hz,
            1 + max_low + max_high,
        )?
    }

    Ok(())
}
