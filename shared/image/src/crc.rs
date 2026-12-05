//! CRC-32 as used by PNG chunks.

const POLYNOMIAL: u32 = 0xedb8_8320;
const TABLE: [u32; 256] = table();

const fn table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;

    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;

        while bit < 8 {
            value = (value >> 1) ^ (POLYNOMIAL & 0u32.wrapping_sub(value & 1));
            bit += 1;
        }

        table[index] = value;
        index += 1;
    }

    table
}

/// CRC-32 of `bytes` as stored in a PNG chunk.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let register = bytes.iter().fold(!0u32, |register, byte| {
        (register >> 8) ^ TABLE[((register as u8) ^ byte) as usize]
    });

    !register
}
