use crate::Error;

struct Bits<'a> {
    bytes: &'a [u8],
    pending: u32,
    count: u8,
}

impl Bits<'_> {
    fn read(&mut self, n: u8) -> Result<u32, Error> {
        while self.count < n {
            let (byte, rest) = self.bytes.split_first().ok_or("truncated deflate")?;
            self.pending |= u32::from(*byte) << self.count;
            self.count += 8;
            self.bytes = rest;
        }
        let value = self.pending & ((1 << n) - 1);
        self.pending >>= n;
        self.count -= n;
        Ok(value)
    }
}

struct Tree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Tree {
    fn new(lengths: &[u8], allow_single: bool) -> Result<Self, Error> {
        let mut counts = [0; 16];
        for &n in lengths.iter().filter(|&&n| n != 0) {
            counts[n as usize] += 1;
        }
        let mut left = 1i32;
        for &count in &counts[1..] {
            left = left * 2 - i32::from(count);
            if left < 0 {
                return Err("oversubscribed deflate tree");
            }
        }
        let mut symbols: Vec<_> = (0..lengths.len() as u16)
            .filter(|&i| lengths[i as usize] != 0)
            .collect();
        symbols.sort_by_key(|&i| lengths[i as usize]);
        if left != 0
            && !(allow_single && (symbols.is_empty() || (symbols.len() == 1 && counts[1] == 1)))
        {
            return Err("incomplete deflate tree");
        }
        Ok(Self { counts, symbols })
    }

    fn symbol(&self, bits: &mut Bits<'_>) -> Result<u16, Error> {
        let (mut code, mut first, mut offset) = (0u32, 0u32, 0usize);
        for &count in &self.counts[1..] {
            code = code * 2 + bits.read(1)?;
            if code < first + u32::from(count) {
                return Ok(self.symbols[offset + (code - first) as usize]);
            }
            first = (first + u32::from(count)) * 2;
            offset += usize::from(count);
        }
        Err("invalid deflate code")
    }
}

fn trees(bits: &mut Bits<'_>) -> Result<(Tree, Tree), Error> {
    let lits = bits.read(5)? as usize + 257;
    let dist = bits.read(5)? as usize + 1;
    let n = bits.read(4)? as usize + 4;
    if lits > 286 {
        return Err("invalid literal count");
    }
    let mut codes = [0; 19];
    for &i in &[
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ][..n]
    {
        codes[i] = bits.read(3)? as u8;
    }
    let tree = Tree::new(&codes, false)?;
    let mut lengths = Vec::with_capacity(lits + dist);
    while lengths.len() < lits + dist {
        let (value, repeat) = match tree.symbol(bits)? {
            v @ 0..=15 => (v as u8, 1),
            16 => (
                *lengths.last().ok_or("missing previous length")?,
                3 + bits.read(2)?,
            ),
            17 => (0, 3 + bits.read(3)?),
            _ => (0, 11 + bits.read(7)?),
        };
        let end = lengths.len() + repeat as usize;
        if end > lits + dist {
            return Err("excess code lengths");
        }
        lengths.resize(end, value);
    }
    if lengths[256] == 0 {
        return Err("missing end code");
    }
    Ok((
        Tree::new(&lengths[..lits], true)?,
        Tree::new(&lengths[lits..], true)?,
    ))
}

// Decode exactly the number of filtered scanline bytes required by the PNG header.
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::similar_names,
    reason = "quality backlog: distinguish local bindings"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
#[expect(
    clippy::excessive_nesting,
    reason = "quality backlog: flatten nested branches"
)]
pub fn decode(
    bytes: &[u8],
    size: usize,
    mut send: impl FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if bytes.len() < 6 {
        return Err("short zlib stream");
    }
    let header = u16::from_be_bytes([bytes[0], bytes[1]]);
    if bytes[0] & 15 != 8 || bytes[0] >> 4 > 7 || bytes[1] & 32 != 0 || !header.is_multiple_of(31) {
        return Err("invalid zlib header");
    }
    let window = 256usize << (bytes[0] >> 4);
    let (body, checksum) = bytes.split_at(bytes.len() - 4);
    let mut bits = Bits {
        bytes: &body[2..],
        pending: 0,
        count: 0,
    };
    let mut out = Vec::with_capacity(size.min(window + 65536 + 258));
    let mut consumed = 0;
    let mut sent = 0;
    let mut checksum_state = (1u32, 0u32);
    let mut flush = |out: &mut Vec<u8>| -> Result<usize, Error> {
        let fresh = &out[sent..];
        send(fresh)?;
        let (mut a, mut b) = checksum_state;
        for chunk in fresh.chunks(5552) {
            for &v in chunk {
                a += u32::from(v);
                b += a;
            }
            a %= 65521;
            b %= 65521;
        }
        checksum_state = (a, b);
        let discard = out.len().saturating_sub(window);
        out.copy_within(discard.., 0);
        out.truncate(out.len() - discard);
        sent = out.len();
        Ok(discard)
    };
    loop {
        let last = bits.read(1)?;
        match bits.read(2)? {
            0 => {
                bits.count = 0;
                bits.pending = 0;
                let n = bits.read(16)?;
                if bits.read(16)? != n ^ 65535 || n as usize > size - consumed - out.len() {
                    return Err("bad stored block");
                }
                let block = bits.bytes.get(..n as usize).ok_or("short stored block")?;
                out.extend_from_slice(block);
                bits.bytes = &bits.bytes[n as usize..];
                if out.len() >= window + 65536 {
                    consumed += flush(&mut out)?;
                }
            }
            ty @ 1..=2 => {
                let (lit, dist) = if ty == 1 {
                    let mut lengths = [8; 288];
                    lengths[144..256].fill(9);
                    lengths[256..280].fill(7);
                    (Tree::new(&lengths, true)?, Tree::new(&[5; 32], true)?)
                } else {
                    trees(&mut bits)?
                };
                loop {
                    if out.len() >= window + 65536 {
                        consumed += flush(&mut out)?;
                    }
                    match lit.symbol(&mut bits)? {
                        b @ 0..=255 if consumed + out.len() < size => out.push(b as u8),
                        256 => break,
                        s @ 257..=285 => {
                            let i = u32::from(s - 257);
                            let n = match i {
                                0..=7 => i + 3,
                                28 => 258,
                                _ => {
                                    let e = (i / 4 - 1) as u8;
                                    3 + ((4 + i % 4) << e) + bits.read(e)?
                                }
                            } as usize;
                            let d = u32::from(dist.symbol(&mut bits)?);
                            if d >= 30 {
                                return Err("reserved distance");
                            }
                            let back = if d < 4 {
                                d + 1
                            } else {
                                let e = (d / 2 - 1) as u8;
                                1 + ((2 + d % 2) << e) + bits.read(e)?
                            } as usize;
                            if back > window || back > out.len() || n > size - consumed - out.len()
                            {
                                return Err("invalid backreference");
                            }
                            let start = out.len() - back;
                            if back == 1 {
                                out.resize(out.len() + n, out[start]);
                            } else {
                                let mut remaining = n;
                                while remaining > 0 {
                                    let count = remaining.min(out.len() - start);
                                    out.extend_from_within(start..start + count);
                                    remaining -= count;
                                }
                            }
                        }
                        _ => return Err("invalid literal or excess output"),
                    }
                }
            }
            _ => return Err("reserved deflate block"),
        }
        if last != 0 {
            break;
        }
    }
    if !bits.bytes.is_empty() || consumed + out.len() != size {
        return Err("unexpected zlib length");
    }
    flush(&mut out)?;
    let (a, b) = checksum_state;
    if ((b << 16) | a).to_be_bytes() != checksum {
        return Err("bad Adler-32");
    }
    Ok(())
}
