//! Standard timing constants from CTA-861 and VESA DMT (edid-decode tables).

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::Timing;

mod vic_table;

use vic_table::VICS;

/// Table row: width, height, hblank, vblank, clock in kHz, interlaced.
type Row = (u32, u32, u32, u32, u32, bool);

/// Byte offset and bit number of a flag in an established timings bitmap.
type FlagBit = (usize, u8);

impl From<Row> for Timing {
    fn from((width, height, hblank, vblank, clock_khz, interlaced): Row) -> Self {
        Self {
            width,
            height,
            hblank,
            vblank,
            clock_khz,
            interlaced,
        }
    }
}

/// Timing of CTA-861 video identification code `vic`, if known.
pub(super) fn vic(vic: u8) -> Option<Timing> {
    let (_, row) = VICS.iter().find(|(code, _)| *code == vic)?;

    Some((*row).into())
}

/// Timing of a 2-byte EDID standard timing `code`, if it names a DMT mode.
pub(super) fn standard(code: u16) -> Option<Timing> {
    let (_, row) = STANDARD.iter().find(|(known, _)| *known == code)?;

    Some((*row).into())
}

/// Timings whose flag bit is set in `bytes`, in table order.
pub(super) fn established(
    bytes: &[u8],
    table: &'static [(FlagBit, Row)],
) -> impl Iterator<Item = Timing> {
    table
        .iter()
        .filter(|((byte, bit), _)| bytes[*byte] & (1 << bit) != 0)
        .map(|(_, row)| (*row).into())
}

/// EDID standard timing codes of VESA DMT modes.
const STANDARD: &[(u16, Row)] = &[
    (0x3119, (640, 400, 192, 45, 31500, false)),
    (0x3140, (640, 480, 160, 45, 25175, false)),
    (0x314c, (640, 480, 192, 40, 31500, false)),
    (0x314f, (640, 480, 200, 20, 31500, false)),
    (0x3159, (640, 480, 192, 29, 36000, false)),
    (0x4540, (800, 600, 256, 28, 40000, false)),
    (0x454c, (800, 600, 240, 66, 50000, false)),
    (0x454f, (800, 600, 256, 25, 49500, false)),
    (0x4559, (800, 600, 248, 31, 56250, false)),
    (0x6140, (1024, 768, 320, 38, 65000, false)),
    (0x614a, (1024, 768, 304, 38, 75000, false)),
    (0x614f, (1024, 768, 288, 32, 78750, false)),
    (0x6159, (1024, 768, 352, 40, 94500, false)),
    (0x714f, (1152, 864, 448, 36, 108000, false)),
    (0x81c0, (1280, 720, 370, 30, 74250, false)),
    (0x8100, (1280, 800, 400, 31, 83500, false)),
    (0x810f, (1280, 800, 416, 38, 106500, false)),
    (0x8119, (1280, 800, 432, 43, 122500, false)),
    (0x8140, (1280, 960, 520, 40, 108000, false)),
    (0x8159, (1280, 960, 448, 51, 148500, false)),
    (0x8180, (1280, 1024, 408, 42, 108000, false)),
    (0x818f, (1280, 1024, 408, 42, 135000, false)),
    (0x8199, (1280, 1024, 448, 48, 157500, false)),
    (0x9040, (1400, 1050, 464, 39, 121750, false)),
    (0x904f, (1400, 1050, 496, 49, 156000, false)),
    (0x9059, (1400, 1050, 512, 55, 179500, false)),
    (0x9500, (1440, 900, 464, 34, 106500, false)),
    (0x950f, (1440, 900, 496, 42, 136750, false)),
    (0x9519, (1440, 900, 512, 48, 157000, false)),
    (0xa9c0, (1600, 900, 200, 100, 108000, false)),
    (0xa940, (1600, 1200, 560, 50, 162000, false)),
    (0xa945, (1600, 1200, 560, 50, 175500, false)),
    (0xa94a, (1600, 1200, 560, 50, 189000, false)),
    (0xa94f, (1600, 1200, 560, 50, 202500, false)),
    (0xa959, (1600, 1200, 560, 50, 229500, false)),
    (0xb300, (1680, 1050, 560, 39, 146250, false)),
    (0xb30f, (1680, 1050, 592, 49, 187000, false)),
    (0xb319, (1680, 1050, 608, 55, 214750, false)),
    (0xc140, (1792, 1344, 656, 50, 204750, false)),
    (0xc14f, (1792, 1344, 664, 73, 261000, false)),
    (0xc940, (1856, 1392, 672, 47, 218250, false)),
    (0xc94f, (1856, 1392, 704, 108, 288000, false)),
    (0xd1c0, (1920, 1080, 280, 45, 148500, false)),
    (0xd100, (1920, 1200, 672, 45, 193250, false)),
    (0xd10f, (1920, 1200, 688, 55, 245250, false)),
    (0xd119, (1920, 1200, 704, 62, 281250, false)),
    (0xd140, (1920, 1440, 680, 60, 234000, false)),
    (0xd14f, (1920, 1440, 720, 60, 297000, false)),
    (0xe1c0, (2048, 1152, 202, 48, 162000, false)),
];

/// Established timings I and II, offsets within the EDID base block.
pub(super) const ESTABLISHED: &[(FlagBit, Row)] = &[
    ((0x23, 7), (720, 400, 180, 49, 28320, false)),
    ((0x23, 6), (720, 400, 180, 49, 35500, false)),
    ((0x23, 5), (640, 480, 160, 45, 25175, false)),
    ((0x23, 4), (640, 480, 224, 45, 30240, false)),
    ((0x23, 3), (640, 480, 192, 40, 31500, false)),
    ((0x23, 2), (640, 480, 200, 20, 31500, false)),
    ((0x23, 1), (800, 600, 224, 25, 36000, false)),
    ((0x23, 0), (800, 600, 256, 28, 40000, false)),
    ((0x24, 7), (800, 600, 240, 66, 50000, false)),
    ((0x24, 6), (800, 600, 256, 25, 49500, false)),
    ((0x24, 5), (832, 624, 320, 43, 57284, false)),
    ((0x24, 4), (1024, 768, 240, 49, 44900, true)),
    ((0x24, 3), (1024, 768, 320, 38, 65000, false)),
    ((0x24, 2), (1024, 768, 304, 38, 75000, false)),
    ((0x24, 1), (1024, 768, 288, 32, 78750, false)),
    ((0x24, 0), (1280, 1024, 408, 42, 135000, false)),
    ((0x25, 7), (1152, 870, 304, 45, 100000, false)),
];

/// Established timings III, offsets within the 18-byte descriptor.
pub(super) const ESTABLISHED_III: &[(FlagBit, Row)] = &[
    ((0x06, 7), (640, 350, 192, 95, 31500, false)),
    ((0x06, 6), (640, 400, 192, 45, 31500, false)),
    ((0x06, 5), (720, 400, 216, 46, 35500, false)),
    ((0x06, 4), (640, 480, 192, 29, 36000, false)),
    ((0x06, 3), (848, 480, 240, 37, 33750, false)),
    ((0x06, 2), (800, 600, 248, 31, 56250, false)),
    ((0x06, 1), (1024, 768, 352, 40, 94500, false)),
    ((0x06, 0), (1152, 864, 448, 36, 108000, false)),
    ((0x07, 7), (1280, 768, 160, 22, 68250, false)),
    ((0x07, 6), (1280, 768, 384, 30, 79500, false)),
    ((0x07, 5), (1280, 768, 416, 37, 102250, false)),
    ((0x07, 4), (1280, 768, 432, 41, 117500, false)),
    ((0x07, 3), (1280, 960, 520, 40, 108000, false)),
    ((0x07, 2), (1280, 960, 448, 51, 148500, false)),
    ((0x07, 1), (1280, 1024, 408, 42, 108000, false)),
    ((0x07, 0), (1280, 1024, 448, 48, 157500, false)),
    ((0x08, 7), (1360, 768, 432, 27, 85500, false)),
    ((0x08, 6), (1440, 900, 160, 26, 88750, false)),
    ((0x08, 5), (1440, 900, 464, 34, 106500, false)),
    ((0x08, 4), (1440, 900, 496, 42, 136750, false)),
    ((0x08, 3), (1440, 900, 512, 48, 157000, false)),
    ((0x08, 2), (1400, 1050, 160, 30, 101000, false)),
    ((0x08, 1), (1400, 1050, 464, 39, 121750, false)),
    ((0x08, 0), (1400, 1050, 496, 49, 156000, false)),
    ((0x09, 7), (1400, 1050, 512, 55, 179500, false)),
    ((0x09, 6), (1680, 1050, 160, 30, 119000, false)),
    ((0x09, 5), (1680, 1050, 560, 39, 146250, false)),
    ((0x09, 4), (1680, 1050, 592, 49, 187000, false)),
    ((0x09, 3), (1680, 1050, 608, 55, 214750, false)),
    ((0x09, 2), (1600, 1200, 560, 50, 162000, false)),
    ((0x09, 1), (1600, 1200, 560, 50, 175500, false)),
    ((0x09, 0), (1600, 1200, 560, 50, 189000, false)),
    ((0x0a, 7), (1600, 1200, 560, 50, 202500, false)),
    ((0x0a, 6), (1600, 1200, 560, 50, 229500, false)),
    ((0x0a, 5), (1792, 1344, 656, 50, 204750, false)),
    ((0x0a, 4), (1792, 1344, 664, 73, 261000, false)),
    ((0x0a, 3), (1856, 1392, 672, 47, 218250, false)),
    ((0x0a, 2), (1856, 1392, 704, 108, 288000, false)),
    ((0x0a, 1), (1920, 1200, 160, 35, 154000, false)),
    ((0x0a, 0), (1920, 1200, 672, 45, 193250, false)),
    ((0x0b, 7), (1920, 1200, 688, 55, 245250, false)),
    ((0x0b, 6), (1920, 1200, 704, 62, 281250, false)),
    ((0x0b, 5), (1920, 1440, 680, 60, 234000, false)),
    ((0x0b, 4), (1920, 1440, 720, 60, 297000, false)),
];

#[test]
fn standard_1024_by_768_at_70_hz() {
    let timing = standard(0x614a).unwrap();
    assert_eq!((timing.width, timing.height), (1024, 768));
    assert_eq!(timing.refresh_hz().round(), 70.);
    assert!(standard(0x614c).is_none());
}
