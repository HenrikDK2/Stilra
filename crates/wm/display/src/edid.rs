//! EDID 1.4 base block decoding (VESA E-EDID Release A, Revision 2, section 3).
use super::*;

const SOURCE: Source = Source::Edid;

/// Fixed header pattern opening every base block (section 3.3).
const HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];

// Base block byte offsets (section 3).
const MANUFACTURER_ID: usize = 0x08;
const PRODUCT_CODE: usize = 0x0a;
const SERIAL_NUMBER: usize = 0x0c;
const VERSION: usize = 0x12;
const REVISION: usize = 0x13;
const VIDEO_INPUT: usize = 0x14;
const SCREEN_WIDTH_CM: usize = 0x15;
const SCREEN_HEIGHT_CM: usize = 0x16;
const FEATURE_SUPPORT: usize = 0x18;
const CHROMATICITY_LOW_BITS: usize = 0x19;
const CHROMATICITY_HIGH_BITS: usize = 0x1b;
const STANDARD_TIMINGS: std::ops::Range<usize> = 0x26..0x36;
const DESCRIPTORS: std::ops::Range<usize> = 0x36..0x7e;
const EXTENSION_COUNT: usize = 0x7e;

/// Video input definition bit 7: digital input, so bits 6:4 encode color depth.
const DIGITAL_INPUT: u8 = 0x80;

/// Feature support bit 1: the first detailed timing is the native mode.
const FIRST_TIMING_IS_NATIVE: u8 = 0x02;

/// Length of one 18-byte descriptor (section 3.10).
const DESCRIPTOR_LEN: usize = 18;

// Display descriptor layout and tags (section 3.10.3).
const DESCRIPTOR_TAG: usize = 3;
const DESCRIPTOR_TEXT: usize = 5;
const ESTABLISHED_TIMINGS_III_TAG: u8 = 0xf7;
const PRODUCT_NAME_TAG: u8 = 0xfc;
const RANGE_LIMITS_TAG: u8 = 0xfd;
const SERIAL_STRING_TAG: u8 = 0xff;

// Display range limits descriptor.
const RANGE_OFFSET_FLAGS: usize = 4;
const RANGE_OFFSET: u16 = 255;
const MIN_VERTICAL_HZ: usize = 5;
const MAX_VERTICAL_HZ: usize = 6;
const MIN_HORIZONTAL_KHZ: usize = 7;
const MAX_HORIZONTAL_KHZ: usize = 8;
const MAX_PIXEL_CLOCK: usize = 9;

/// Checks header, version, block count and every block checksum.
/// Returns the base block.
pub(super) fn validate(bytes: &[u8]) -> Result<&[u8; EDID_BLOCK_LEN], Error> {
    let base = bytes
        .first_chunk::<EDID_BLOCK_LEN>()
        .ok_or("truncated EDID base")?;

    if base[..HEADER.len()] != HEADER {
        return Err("invalid EDID header");
    }

    if base[VERSION] != 1 || base[REVISION] != 4 {
        return Err("expected EDID 1.4");
    }

    let block_count = usize::from(base[EXTENSION_COUNT]) + 1;

    if bytes.len() != block_count * EDID_BLOCK_LEN {
        return Err("EDID block count mismatch");
    }

    let blocks = bytes.as_chunks::<EDID_BLOCK_LEN>().0;

    if !blocks.iter().all(|block| checksum(block)) {
        return Err("invalid EDID block checksum");
    }

    Ok(base)
}

/// Decodes identity, chromaticity, descriptors and timings of a validated base block.
pub(super) fn parse_base(base: &[u8; EDID_BLOCK_LEN]) -> Result<Capabilities, Error> {
    let serial = u32::from_le_bytes([
        base[SERIAL_NUMBER],
        base[SERIAL_NUMBER + 1],
        base[SERIAL_NUMBER + 2],
        base[SERIAL_NUMBER + 3],
    ]);

    let mut capabilities = Capabilities {
        manufacturer: Some(SOURCE.field(manufacturer(base)?)),
        product: Some(SOURCE.field(le(base, PRODUCT_CODE))),
        serial: Some(SOURCE.field(serial)),
        size_mm: screen_size_mm(base).map(|size| SOURCE.field(size)),
        primaries: Some(SOURCE.field(primaries(base))),
        max_bpc: max_bits_per_color(base).map(|depth| SOURCE.field(depth)),
        ..Default::default()
    };

    let first_is_native = base[FEATURE_SUPPORT] & FIRST_TIMING_IS_NATIVE != 0;
    let descriptors = base[DESCRIPTORS].as_chunks::<DESCRIPTOR_LEN>().0;

    for (index, descriptor) in descriptors.iter().enumerate() {
        let preferred = index == 0 && first_is_native;
        parse_descriptor(&mut capabilities, descriptor, preferred)?;
    }

    for timing in timings::established(base, timings::ESTABLISHED) {
        capabilities.add_mode(timing, SOURCE, false)
    }

    for code in base[STANDARD_TIMINGS].as_chunks::<2>().0 {
        if let Some(timing) = timings::standard(u16::from_be_bytes(*code)) {
            capabilities.add_mode(timing, SOURCE, false)
        }
    }

    Ok(capabilities)
}

/// Three-letter PNP ID: three 5-bit letters where 1 is 'A'.
fn manufacturer(base: &[u8; EDID_BLOCK_LEN]) -> Result<String, Error> {
    let id = u16::from_be_bytes([base[MANUFACTURER_ID], base[MANUFACTURER_ID + 1]]);
    let mut name = String::new();

    for shift in [10, 5, 0] {
        let letter = ((id >> shift) & 31) as u8;

        if !(1..=26).contains(&letter) {
            return Err("invalid manufacturer");
        }

        name.push(char::from(b'A' - 1 + letter))
    }

    Ok(name)
}

/// Screen size in mm, or `None` when the display reports no fixed size.
fn screen_size_mm(base: &[u8; EDID_BLOCK_LEN]) -> Option<[f64; 2]> {
    let width_cm = base[SCREEN_WIDTH_CM];
    let height_cm = base[SCREEN_HEIGHT_CM];

    (width_cm != 0 && height_cm != 0)
        .then(|| [f64::from(width_cm) * 10., f64::from(height_cm) * 10.])
}

/// Bits per color of a digital input; depth codes 1..=6 mean 6..=16 bits.
fn max_bits_per_color(base: &[u8; EDID_BLOCK_LEN]) -> Option<u8> {
    let video_input = base[VIDEO_INPUT];
    let depth_code = (video_input >> 4) & 7;
    let digital = video_input & DIGITAL_INPUT != 0;

    (digital && (1..=6).contains(&depth_code)).then(|| 4 + depth_code * 2)
}

/// Red, green, blue and white chromaticity (section 3.7).
fn primaries(base: &[u8; EDID_BLOCK_LEN]) -> Primaries {
    std::array::from_fn(|point| {
        [
            chromaticity_coordinate(base, 2 * point),
            chromaticity_coordinate(base, 2 * point + 1),
        ]
    })
}

/// Coordinate `index` of Rx, Ry, Gx, Gy, Bx, By, Wx, Wy as a 10-bit fraction.
/// The high 8 bits each have a byte; the low 2 bits are packed four per byte.
fn chromaticity_coordinate(base: &[u8; EDID_BLOCK_LEN], index: usize) -> f64 {
    let low_byte = base[CHROMATICITY_LOW_BITS + index / 4];
    let low_bits = (low_byte >> (6 - 2 * (index % 4))) & 3;
    let high_bits = u16::from(base[CHROMATICITY_HIGH_BITS + index]);

    f64::from(high_bits * 4 + u16::from(low_bits)) / 1024.
}

/// A descriptor holds a detailed timing unless its pixel clock is zero,
/// in which case it is a display descriptor identified by its tag.
fn parse_descriptor(
    capabilities: &mut Capabilities,
    descriptor: &[u8; DESCRIPTOR_LEN],
    preferred: bool,
) -> Result<(), Error> {
    if le(descriptor, 0) != 0 {
        return capabilities.add_detailed_timing(descriptor, SOURCE, preferred);
    }

    match descriptor[DESCRIPTOR_TAG] {
        ESTABLISHED_TIMINGS_III_TAG => {
            for timing in timings::established(descriptor, timings::ESTABLISHED_III) {
                capabilities.add_mode(timing, SOURCE, false)
            }
        }
        PRODUCT_NAME_TAG => capabilities.name = Some(SOURCE.field(descriptor_text(descriptor))),
        SERIAL_STRING_TAG => {
            capabilities.serial_text = Some(SOURCE.field(descriptor_text(descriptor)))
        }
        RANGE_LIMITS_TAG => capabilities.limits = Some(SOURCE.field(range_limits(descriptor))),
        tag => capabilities.unsupported.push(SOURCE.field(tag)),
    }

    Ok(())
}

/// Descriptor text, ending at the first padding character.
fn descriptor_text(descriptor: &[u8; DESCRIPTOR_LEN]) -> String {
    String::from_utf8_lossy(&descriptor[DESCRIPTOR_TEXT..])
        .trim_end_matches([' ', '\n', '\0'])
        .to_owned()
}

fn range_limits(descriptor: &[u8; DESCRIPTOR_LEN]) -> RangeLimits {
    RangeLimits {
        vertical_hz: [
            range_rate(descriptor, MIN_VERTICAL_HZ, 1),
            range_rate(descriptor, MAX_VERTICAL_HZ, 2),
        ],
        horizontal_khz: [
            range_rate(descriptor, MIN_HORIZONTAL_KHZ, 4),
            range_rate(descriptor, MAX_HORIZONTAL_KHZ, 8),
        ],
        max_clock_mhz: u16::from(descriptor[MAX_PIXEL_CLOCK]) * 10,
    }
}

/// Rate byte at `offset`, plus 255 when its `flag` bit is set in the offset flags.
fn range_rate(descriptor: &[u8; DESCRIPTOR_LEN], offset: usize, flag: u8) -> u16 {
    let extra = if descriptor[RANGE_OFFSET_FLAGS] & flag != 0 {
        RANGE_OFFSET
    } else {
        0
    };

    u16::from(descriptor[offset]) + extra
}

impl Capabilities {
    /// Adds the mode of an 18-byte detailed timing descriptor (section 3.10.2),
    /// shared by the base block and CTA-861 extensions.
    pub(super) fn add_detailed_timing(
        &mut self,
        descriptor: &[u8; DESCRIPTOR_LEN],
        source: Source,
        preferred: bool,
    ) -> Result<(), Error> {
        let timing = detailed_timing(descriptor)?;
        self.add_mode(timing, source, preferred);

        Ok(())
    }
}

// Detailed timing descriptor layout (section 3.10.2).
const PIXEL_CLOCK: usize = 0;
const HORIZONTAL_ACTIVE: usize = 2;
const HORIZONTAL_BLANK: usize = 3;
const HORIZONTAL_HIGH_BITS: usize = 4;
const VERTICAL_ACTIVE: usize = 5;
const VERTICAL_BLANK: usize = 6;
const VERTICAL_HIGH_BITS: usize = 7;
const TIMING_FLAGS: usize = 17;
const INTERLACED: u8 = 0x80;

fn detailed_timing(descriptor: &[u8; DESCRIPTOR_LEN]) -> Result<Timing, Error> {
    let horizontal_high = descriptor[HORIZONTAL_HIGH_BITS];
    let vertical_high = descriptor[VERTICAL_HIGH_BITS];

    let width = twelve_bit(descriptor[HORIZONTAL_ACTIVE], horizontal_high >> 4);
    let hblank = twelve_bit(descriptor[HORIZONTAL_BLANK], horizontal_high & 15);
    let mut height = twelve_bit(descriptor[VERTICAL_ACTIVE], vertical_high >> 4);
    let mut vblank = twelve_bit(descriptor[VERTICAL_BLANK], vertical_high & 15);

    if width == 0 || height == 0 {
        return Err("empty detailed timing");
    }

    // Interlaced descriptors give per-field values; store per frame.
    let interlaced = descriptor[TIMING_FLAGS] & INTERLACED != 0;

    if interlaced {
        height *= 2;
        vblank = vblank * 2 + 1
    }

    Ok(Timing {
        width,
        height,
        hblank,
        vblank,
        clock_khz: u32::from(le(descriptor, PIXEL_CLOCK)) * 10,
        interlaced,
    })
}

/// Joins a low byte with the high nibble packed beside a sibling value.
fn twelve_bit(low_byte: u8, high_nibble: u8) -> u32 {
    u32::from(low_byte) + (u32::from(high_nibble) << 8)
}
