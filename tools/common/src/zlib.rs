//! CRC-32 and a zlib (RFC 1950/1951) decoder, enough to validate PNG evidence without a crate.

use super::Result;

/// CRC-32 (IEEE) as in zlib's `crc32`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;

    for &byte in data {
        crc ^= u32::from(byte);

        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }

    !crc
}

struct Bits<'a> {
    data: &'a [u8],
    bit: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: u32) -> Result<u32> {
        let mut value = 0;

        for shift in 0..count {
            let byte = *self
                .data
                .get(self.bit / 8)
                .ok_or("zlib: truncated stream")?;
            value |= u32::from((byte >> (self.bit % 8)) & 1) << shift;
            self.bit += 1;
        }

        Ok(value)
    }
}

/// Canonical Huffman code: how many codes per length and the symbols in code order.
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self> {
        let mut count = [0u16; 16];

        for &length in lengths {
            count[usize::from(length)] += 1;
        }

        let mut left = 1i32;

        for &used in &count[1..] {
            left = (left << 1) - i32::from(used);

            if left < 0 {
                return Err("zlib: over-subscribed code".into());
            }
        }

        let mut offset = [0u16; 16];

        for length in 1..15 {
            offset[length + 1] = offset[length] + count[length];
        }

        let mut symbol = vec![0u16; lengths.len()];

        for (index, &length) in lengths.iter().enumerate() {
            if length != 0 {
                symbol[usize::from(offset[usize::from(length)])] = index as u16;
                offset[usize::from(length)] += 1;
            }
        }

        Ok(Self { count, symbol })
    }

    fn decode(&self, bits: &mut Bits) -> Result<usize> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);

        for length in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.count[length]);

            if code - count < first {
                return Ok(usize::from(self.symbol[(index + (code - first)) as usize]));
            }

            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }

        Err("zlib: invalid code".into())
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed() -> Result<(Huffman, Huffman)> {
    let mut lengths = [8u8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);

    Ok((Huffman::new(&lengths)?, Huffman::new(&[5u8; 30])?))
}

fn dynamic(bits: &mut Bits) -> Result<(Huffman, Huffman)> {
    let literals = bits.take(5)? as usize + 257;
    let distances = bits.take(5)? as usize + 1;
    let codes = bits.take(4)? as usize + 4;

    if literals > 286 || distances > 30 {
        return Err("zlib: too many codes".into());
    }

    let mut lengths = [0u8; 19];

    for &slot in &CODE_ORDER[..codes] {
        lengths[slot] = bits.take(3)? as u8;
    }

    let table = Huffman::new(&lengths)?;
    let mut all = vec![0u8; literals + distances];
    let mut at = 0;

    while at < all.len() {
        let symbol = table.decode(bits)?;

        if symbol < 16 {
            all[at] = symbol as u8;
            at += 1;
            continue;
        }

        let (value, repeat) = match symbol {
            16 => (
                *all.get(at.wrapping_sub(1)).ok_or("zlib: bad repeat")?,
                3 + bits.take(2)?,
            ),
            17 => (0, 3 + bits.take(3)?),
            _ => (0, 11 + bits.take(7)?),
        };

        if at + repeat as usize > all.len() {
            return Err("zlib: bad repeat".into());
        }

        all[at..at + repeat as usize].fill(value);
        at += repeat as usize;
    }

    Ok((
        Huffman::new(&all[..literals])?,
        Huffman::new(&all[literals..])?,
    ))
}

fn block(bits: &mut Bits, out: &mut Vec<u8>, codes: &(Huffman, Huffman)) -> Result<()> {
    loop {
        let symbol = codes.0.decode(bits)?;

        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return Ok(()),
            257..=285 => {
                let index = symbol - 257;
                let length = usize::from(LENGTH_BASE[index])
                    + bits.take(u32::from(LENGTH_EXTRA[index]))? as usize;
                let slot = codes.1.decode(bits)?;
                let (base, extra) = (
                    DISTANCE_BASE.get(slot).ok_or("zlib: bad distance")?,
                    DISTANCE_EXTRA[slot],
                );
                let distance = usize::from(*base) + bits.take(u32::from(extra))? as usize;

                if distance > out.len() {
                    return Err("zlib: distance too far back".into());
                }

                for _ in 0..length {
                    out.push(out[out.len() - distance]);
                }
            }
            _ => return Err("zlib: invalid symbol".into()),
        }
    }
}

/// Decompress a zlib stream (header, deflate blocks, Adler-32 not verified).
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 2
        || data[0] & 0x0f != 8
        || (u16::from(data[0]) << 8 | u16::from(data[1])) % 31 != 0
    {
        return Err("zlib: bad header".into());
    }

    let mut bits = Bits {
        data: &data[2..],
        bit: 0,
    };
    let mut out = Vec::new();

    loop {
        let last = bits.take(1)? == 1;

        match bits.take(2)? {
            0 => {
                bits.bit = bits.bit.div_ceil(8) * 8;
                let at = bits.bit / 8;
                let head = bits.data.get(at..at + 4).ok_or("zlib: truncated stream")?;
                let size = usize::from(head[0]) | usize::from(head[1]) << 8;

                if head[2] != !head[0] || head[3] != !head[1] {
                    return Err("zlib: bad stored length".into());
                }

                out.extend_from_slice(
                    bits.data
                        .get(at + 4..at + 4 + size)
                        .ok_or("zlib: truncated stream")?,
                );
                bits.bit += (4 + size) * 8;
            }
            1 => block(&mut bits, &mut out, &fixed()?)?,
            2 => {
                let codes = dynamic(&mut bits)?;
                block(&mut bits, &mut out, &codes)?;
            }
            _ => return Err("zlib: invalid block type".into()),
        }

        if last {
            return Ok(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `zlib.compress(text, 9)`: one dynamic-Huffman block.
    const DYNAMIC: &[u8] = &[
        0x78, 0xda, 0x4d, 0xd0, 0x6b, 0x8e, 0xc5, 0x10, 0x00, 0x40, 0xe1, 0x2d, 0xa9, 0xe2, 0x2a,
        0xd2, 0x8b, 0x0a, 0xa2, 0xf5, 0x28, 0xda, 0xda, 0xff, 0x4a, 0xa6, 0x93, 0xcc, 0x8f, 0x39,
        0x2b, 0xf8, 0x72, 0xc0, 0x04, 0x11, 0xa1, 0x7c, 0x55, 0xc6, 0x1f, 0xe5, 0x9a, 0x08, 0x57,
        0x2e, 0x76, 0xb8, 0x48, 0x5f, 0x06, 0x55, 0xa1, 0xa1, 0xd5, 0x37, 0x2c, 0xf7, 0x87, 0xd9,
        0xf6, 0x31, 0x27, 0x31, 0x95, 0xba, 0x5b, 0x1c, 0xf3, 0xd6, 0x45, 0xc4, 0x0e, 0xe8, 0xeb,
        0x5b, 0x45, 0xe1, 0x99, 0x17, 0x71, 0xae, 0x5d, 0x0d, 0x8b, 0x76, 0x56, 0xd5, 0x14, 0x58,
        0x33, 0x38, 0xab, 0x39, 0xc9, 0x39, 0x6b, 0xd2, 0x1c, 0x07, 0x69, 0x5b, 0x46, 0x32, 0x1c,
        0xd6, 0xa0, 0x19, 0xec, 0xd1, 0x4a, 0x86, 0x9e, 0x1a, 0xbd, 0x91, 0x82, 0x62, 0x38, 0xee,
        0x5e, 0x4b, 0x4e, 0xf1, 0xb7, 0x94, 0x4b, 0xed, 0xf7, 0x80, 0x98, 0x0a, 0x69, 0x7c, 0xac,
        0x0f, 0x62, 0xd2, 0xbe, 0x20, 0xa6, 0x43, 0x85, 0xdc, 0xa4, 0xb1, 0x6c, 0x09, 0x70, 0xd7,
        0x88, 0xce, 0xb3, 0x4c, 0xb3, 0xca, 0xd8, 0x34, 0x16, 0x26, 0x55, 0xd9, 0x8e, 0xec, 0x50,
        0x7d, 0x3d, 0xff, 0x3c, 0xf5, 0x7b, 0x69, 0xe0, 0x70, 0x14, 0x7d, 0x9b, 0x0f, 0x71, 0x3b,
        0x5a, 0x0d, 0x39, 0xcd, 0xa7, 0x59, 0xf6, 0xec, 0x12, 0x37, 0xbf, 0xa2, 0x16, 0x14, 0x1d,
        0xc5, 0xcb, 0xe5, 0x05, 0x39, 0xc5, 0xc9, 0x74, 0x95, 0xc3, 0x1b, 0xb5, 0x72, 0x4a, 0x10,
        0x9c, 0xc0, 0x78, 0xde, 0x06, 0xf8, 0xbf, 0xe7, 0x07, 0xe4, 0x3a, 0x4f, 0xcf,
    ];

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn stored_fixed_and_dynamic_blocks_decode() {
        assert_eq!(
            decompress(&[0x78, 1, 1, 3, 0, 0xfc, 0xff, b'a', b'b', b'c']).unwrap(),
            b"abc"
        );
        // zlib.compress(b"hello hello hello hello") at level 9 (fixed Huffman with a match).
        let fixed = [
            0x78, 0xda, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03,
            0x08, 0xb1,
        ];
        assert_eq!(decompress(&fixed).unwrap(), b"hello hello hello hello");
        let text: Vec<u8> = (0..300usize)
            .map(|i| ((i * i / 7 + i) % 41 + 48) as u8)
            .collect();
        assert_eq!(decompress(DYNAMIC).unwrap(), text);
        assert!(decompress(&[0x78, 1, 1]).is_err());
        assert!(decompress(&[0, 0, 0]).is_err());
    }
}
