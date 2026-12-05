//! Deflate length and distance symbol tables (RFC 1951 section 3.2.5).

pub(super) const END_OF_BLOCK: usize = 256;
pub(super) const LITERAL_SYMBOLS: usize = 286;
pub(super) const DISTANCE_SYMBOLS: usize = 30;
pub(super) const MIN_MATCH: usize = 3;
pub(super) const MAX_MATCH: usize = 258;
pub(super) const WINDOW: usize = 32768;

const FIRST_LENGTH_SYMBOL: usize = 257;
const LENGTH_CODES: usize = 29;

pub(super) const LENGTH_BASE: [u16; LENGTH_CODES] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];

pub(super) const LENGTH_EXTRA: [u8; LENGTH_CODES] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

/// Length code (0-based) of every match length up to `MAX_MATCH`.
const LENGTH_CODE: [u8; MAX_MATCH + 1] = length_codes();

const fn length_codes() -> [u8; MAX_MATCH + 1] {
    let mut table = [0; MAX_MATCH + 1];
    let mut length = MIN_MATCH;

    while length <= MAX_MATCH {
        let mut code = LENGTH_CODES - 1;

        while LENGTH_BASE[code] as usize > length {
            code -= 1;
        }

        table[length] = code as u8;
        length += 1;
    }

    table
}

/// Literal/length symbol, extra-bit count and extra-bit value of a match length.
pub(super) fn length_symbol(length: usize) -> (usize, u32, u32) {
    let code = LENGTH_CODE[length] as usize;
    let extra_bits = u32::from(LENGTH_EXTRA[code]);
    let extra = (length - LENGTH_BASE[code] as usize) as u32;

    (FIRST_LENGTH_SYMBOL + code, extra_bits, extra)
}

/// Distance symbol, extra-bit count and extra-bit value of a match distance.
pub(super) fn distance_symbol(distance: usize) -> (usize, u32, u32) {
    if distance <= 4 {
        return (distance - 1, 0, 0);
    }

    let offset = distance - 1;
    let top_bit = usize::BITS - 1 - offset.leading_zeros();
    let half = (offset >> (top_bit - 1)) & 1;
    let extra_bits = top_bit - 1;
    let extra = (offset & ((1 << extra_bits) - 1)) as u32;

    (2 * top_bit as usize + half, extra_bits, extra)
}
