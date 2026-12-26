//! DEFLATE (RFC 1951) decoder after zlib's `puff`: stored, fixed and dynamic blocks, with
//! every malformed stream rejected. Callers verify the checksum and length of the output.
//!
//! The launcher includes this file by path, because it is built with plain rustc: std only, and
//! nothing from the rest of this crate.

pub type Fail = &'static str;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    buffer: u32,
    count: u32,
}

impl Bits<'_> {
    fn take(&mut self, need: u32) -> Result<u32, Fail> {
        while self.count < need {
            let byte = *self.data.get(self.at).ok_or("deflate stream ends early")?;
            self.at += 1;
            self.buffer |= u32::from(byte) << self.count;
            self.count += 8;
        }
        let value = self.buffer & ((1u32 << need) - 1);
        self.buffer = if need == 32 { 0 } else { self.buffer >> need };
        self.count -= need;
        Ok(value)
    }
}

/// Canonical Huffman code: number of codes per length and symbols in code order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    /// Build from per-symbol code lengths; `incomplete` permits one distance code only.
    fn new(lengths: &[u8], incomplete: bool) -> Result<Huffman, Fail> {
        let mut counts = [0u16; 16];
        for length in lengths {
            counts[usize::from(*length)] += 1;
        }
        let mut left: i32 = 1;
        for count in &counts[1..] {
            left = left * 2 - i32::from(*count);
            if left < 0 {
                return Err("over-subscribed Huffman code");
            }
        }
        // Like zlib: an incomplete literal or distance code may only be empty or one 1-bit code.
        let used = lengths.len() - usize::from(counts[0]);
        if left > 0 && !(incomplete && (used == 0 || (used == 1 && counts[1] == 1))) {
            return Err("incomplete Huffman code");
        }
        let mut offsets = [0u16; 16];
        for length in 1..15 {
            offsets[length + 1] = offsets[length] + counts[length];
        }
        let mut symbols = vec![0; lengths.len()];
        for (symbol, length) in lengths.iter().enumerate() {
            if *length != 0 {
                let slot = &mut offsets[usize::from(*length)];
                symbols[usize::from(*slot)] =
                    u16::try_from(symbol).map_err(|_| "too many symbols")?;
                *slot += 1;
            }
        }
        counts[0] = 0;
        Ok(Huffman { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits) -> Result<u16, Fail> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..16 {
            code |= i32::try_from(bits.take(1)?).unwrap_or(0);
            let count = i32::from(self.counts[length]);
            if code - count < first {
                let slot = usize::try_from(index + (code - first)).map_err(|_| "bad code")?;
                return self.symbols.get(slot).copied().ok_or("bad code");
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code")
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
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Inflate one raw DEFLATE stream; returns the output and the number of input bytes used.
pub fn inflate(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize), Fail> {
    let mut bits = Bits {
        data,
        at: 0,
        buffer: 0,
        count: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => stored(&mut bits, &mut out, limit)?,
            1 => {
                let (lengths, distances) = fixed()?;
                codes(&mut bits, &mut out, &lengths, &distances, limit)?;
            }
            2 => {
                let (lengths, distances) = dynamic(&mut bits)?;
                codes(&mut bits, &mut out, &lengths, &distances, limit)?;
            }
            _ => return Err("invalid deflate block type"),
        }
        if last {
            return Ok((out, bits.at));
        }
    }
}

fn stored(bits: &mut Bits, out: &mut Vec<u8>, limit: usize) -> Result<(), Fail> {
    bits.buffer = 0;
    bits.count = 0;
    let header = bits
        .data
        .get(bits.at..bits.at + 4)
        .ok_or("stored block ends early")?;
    let length = u16::from_le_bytes([header[0], header[1]]);
    if length != !u16::from_le_bytes([header[2], header[3]]) {
        return Err("stored block length mismatch");
    }
    bits.at += 4;
    check_output(out, limit, usize::from(length))?;
    let end = bits.at + usize::from(length);
    out.extend_from_slice(
        bits.data
            .get(bits.at..end)
            .ok_or("stored block ends early")?,
    );
    bits.at = end;
    Ok(())
}

fn fixed() -> Result<(Huffman, Huffman), Fail> {
    let mut lengths = [0u8; 288];
    lengths[..144].fill(8);
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    lengths[280..].fill(8);
    // 32 distance codes keep the fixed code complete; symbols 30 and 31 are rejected on use.
    Ok((
        Huffman::new(&lengths, false)?,
        Huffman::new(&[5; 32], false)?,
    ))
}

fn dynamic(bits: &mut Bits) -> Result<(Huffman, Huffman), Fail> {
    let literal_count = usize::try_from(bits.take(5)?).unwrap_or(0) + 257;
    let distance_count = usize::try_from(bits.take(5)?).unwrap_or(0) + 1;
    let code_count = usize::try_from(bits.take(4)?).unwrap_or(0) + 4;
    if literal_count > 286 || distance_count > 30 {
        return Err("bad dynamic block counts");
    }
    let mut code_lengths = [0u8; 19];
    for slot in &ORDER[..code_count] {
        code_lengths[*slot] = u8::try_from(bits.take(3)?).unwrap_or(0);
    }
    let lencode = Huffman::new(&code_lengths, false)?;
    let mut lengths = vec![0u8; literal_count + distance_count];
    let mut index = 0;
    while index < lengths.len() {
        let symbol = lencode.decode(bits)?;
        let (value, repeat) = match symbol {
            0..=15 => (u8::try_from(symbol).unwrap_or(0), 1),
            16 if index == 0 => return Err("repeat with no previous length"),
            16 => (lengths[index - 1], 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            _ => (0, 11 + bits.take(7)?),
        };
        let repeat = usize::try_from(repeat).unwrap_or(usize::MAX);
        if index + repeat > lengths.len() {
            return Err("too many code lengths");
        }
        lengths[index..index + repeat].fill(value);
        index += repeat;
    }
    if lengths[256] == 0 {
        return Err("no end-of-block code");
    }
    let literals = Huffman::new(&lengths[..literal_count], true)?;
    let distances = Huffman::new(&lengths[literal_count..], true)?;
    Ok((literals, distances))
}

fn codes(
    bits: &mut Bits,
    out: &mut Vec<u8>,
    lengths: &Huffman,
    distances: &Huffman,
    limit: usize,
) -> Result<(), Fail> {
    loop {
        let symbol = usize::from(lengths.decode(bits)?);
        if symbol < 256 {
            check_output(out, limit, 1)?;
            out.push(u8::try_from(symbol).unwrap_or(0));
            continue;
        }
        if symbol == 256 {
            return Ok(());
        }
        let slot = symbol - 257;
        if slot >= 29 {
            return Err("invalid length symbol");
        }
        let length = usize::from(LENGTH_BASE[slot]) + extra(bits, LENGTH_EXTRA[slot])?;
        let code = usize::from(distances.decode(bits)?);
        if code >= 30 {
            return Err("invalid distance symbol");
        }
        let distance = usize::from(DISTANCE_BASE[code]) + extra(bits, DISTANCE_EXTRA[code])?;
        if distance > out.len() {
            return Err("distance too far back");
        }

        check_output(out, limit, length)?;
        let start = out.len() - distance;
        for offset in 0..length {
            out.push(out[start + offset]);
        }
    }
}

fn extra(bits: &mut Bits, count: u8) -> Result<usize, Fail> {
    Ok(usize::try_from(bits.take(u32::from(count))?).unwrap_or(0))
}

fn check_output(out: &[u8], limit: usize, additional: usize) -> Result<(), Fail> {
    if additional > limit - out.len() {
        return Err("inflated data exceeds the limit");
    }
    Ok(())
}
