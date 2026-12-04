//! Deflate bit reader and canonical Huffman trees (RFC 1951 sections 3.1 and 3.2).

use crate::Error;

/// Longest Huffman code a deflate tree may use.
const MAX_CODE_BITS: usize = 15;

/// Literal/length symbol that ends a compressed block.
pub(super) const END_OF_BLOCK: u16 = 256;

/// Largest literal/length symbol count a dynamic header may declare.
const MAX_LITERAL_CODES: usize = 286;

/// Code length repeat symbols in a dynamic block header.
/// Symbol 18 (repeat a zero length 11 to 138 times) is the remaining case.
const COPY_PREVIOUS_LENGTH: u16 = 16;
const REPEAT_ZERO_SHORT: u16 = 17;

/// Order in which the code length alphabet's own code lengths are stored.
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Least-significant-bit-first reader over a deflate stream.
///
/// Invariant: `bit_count < 8` after every read, so `align_to_byte` drops
/// only the unread bits of the current byte.
pub(super) struct Bits<'a> {
    /// Input bytes not yet moved into `pending`.
    pub(super) bytes: &'a [u8],
    /// Buffered bits; the next bit to read is bit 0.
    pending: u32,
    /// Number of valid bits in `pending`.
    bit_count: u8,
}

impl<'a> Bits<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pending: 0,
            bit_count: 0,
        }
    }

    /// Reads `width` bits (at most 16) as an unsigned integer.
    pub(super) fn read(&mut self, width: u8) -> Result<u32, Error> {
        while self.bit_count < width {
            let (byte, rest) = self.bytes.split_first().ok_or("truncated deflate")?;
            self.pending |= u32::from(*byte) << self.bit_count;
            self.bit_count += 8;
            self.bytes = rest;
        }

        let value = self.pending & ((1 << width) - 1);
        self.pending >>= width;
        self.bit_count -= width;

        Ok(value)
    }

    /// Discards the rest of the current partially read byte.
    pub(super) fn align_to_byte(&mut self) {
        self.bit_count = 0;
        self.pending = 0;
    }
}

/// How `Tree::new` treats code lengths that leave unused codes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Incomplete {
    Reject,
    /// Allow an empty tree or a single one-bit code, as RFC 1951 permits
    /// for distance trees.
    AllowSingleCode,
}

/// Canonical Huffman decoding table.
pub(super) struct Tree {
    /// Number of codes of each bit length; index 0 is unused.
    counts: [u16; MAX_CODE_BITS + 1],
    /// Symbols ordered by code length, then by symbol value.
    symbols: Vec<u16>,
}

impl Tree {
    fn new(lengths: &[u8], incomplete: Incomplete) -> Result<Self, Error> {
        let mut counts = [0; MAX_CODE_BITS + 1];

        for &length in lengths.iter().filter(|&&length| length != 0) {
            counts[length as usize] += 1;
        }

        // Count the codes still unassigned after each length; negative means oversubscribed.
        let mut unused_codes = 1i32;

        for &count in &counts[1..] {
            unused_codes = unused_codes * 2 - i32::from(count);

            if unused_codes < 0 {
                return Err("oversubscribed deflate tree");
            }
        }

        let mut symbols: Vec<_> = (0..lengths.len() as u16)
            .filter(|&symbol| lengths[symbol as usize] != 0)
            .collect();
        symbols.sort_by_key(|&symbol| lengths[symbol as usize]);

        let single_code = symbols.is_empty() || (symbols.len() == 1 && counts[1] == 1);
        let allowed = incomplete == Incomplete::AllowSingleCode && single_code;

        if unused_codes != 0 && !allowed {
            return Err("incomplete deflate tree");
        }

        Ok(Self { counts, symbols })
    }

    /// Decodes one symbol, reading the code bit by bit.
    pub(super) fn symbol(&self, bits: &mut Bits<'_>) -> Result<u16, Error> {
        let mut code = 0u32;
        let mut first_code = 0u32;
        let mut first_index = 0usize;

        for &count in &self.counts[1..] {
            code = code * 2 + bits.read(1)?;

            if code < first_code + u32::from(count) {
                return Ok(self.symbols[first_index + (code - first_code) as usize]);
            }

            first_code = (first_code + u32::from(count)) * 2;
            first_index += usize::from(count);
        }

        Err("invalid deflate code")
    }
}

/// Literal/length and distance trees of one compressed block.
pub(super) struct Trees {
    pub(super) literals: Tree,
    pub(super) distances: Tree,
}

impl Trees {
    /// Builds the fixed trees of block type 1.
    pub(super) fn fixed() -> Result<Self, Error> {
        // RFC 1951 section 3.2.6: 0-143 use 8 bits, 144-255 use 9, 256-279 use 7, 280-287 use 8.
        let mut literal_lengths = [8; 288];
        literal_lengths[144..256].fill(9);
        literal_lengths[256..280].fill(7);

        Ok(Self {
            literals: Tree::new(&literal_lengths, Incomplete::AllowSingleCode)?,
            distances: Tree::new(&[5; 32], Incomplete::AllowSingleCode)?,
        })
    }

    /// Reads the tree description at the start of a block of type 2.
    pub(super) fn dynamic(bits: &mut Bits<'_>) -> Result<Self, Error> {
        // HLIT, HDIST and HCLEN are stored minus their smallest legal values.
        let literal_count = bits.read(5)? as usize + 257;
        let distance_count = bits.read(5)? as usize + 1;
        let code_length_count = bits.read(4)? as usize + 4;

        if literal_count > MAX_LITERAL_CODES {
            return Err("invalid literal count");
        }

        let mut code_length_lengths = [0; 19];

        for &symbol in &CODE_LENGTH_ORDER[..code_length_count] {
            code_length_lengths[symbol] = bits.read(3)? as u8;
        }

        let code_length_tree = Tree::new(&code_length_lengths, Incomplete::Reject)?;

        let lengths = read_code_lengths(bits, &code_length_tree, literal_count + distance_count)?;

        if lengths[END_OF_BLOCK as usize] == 0 {
            return Err("missing end code");
        }

        let (literal_lengths, distance_lengths) = lengths.split_at(literal_count);

        Ok(Self {
            literals: Tree::new(literal_lengths, Incomplete::AllowSingleCode)?,
            distances: Tree::new(distance_lengths, Incomplete::AllowSingleCode)?,
        })
    }
}

/// Decodes `total` run-length coded code lengths.
fn read_code_lengths(bits: &mut Bits<'_>, tree: &Tree, total: usize) -> Result<Vec<u8>, Error> {
    let mut lengths = Vec::with_capacity(total);

    while lengths.len() < total {
        let (length, repeat) = match tree.symbol(bits)? {
            literal @ 0..=15 => (literal as u8, 1),
            COPY_PREVIOUS_LENGTH => (
                *lengths.last().ok_or("missing previous length")?,
                3 + bits.read(2)?,
            ),
            REPEAT_ZERO_SHORT => (0, 3 + bits.read(3)?),
            _ => (0, 11 + bits.read(7)?),
        };

        let end = lengths.len() + repeat as usize;

        if end > total {
            return Err("excess code lengths");
        }

        lengths.resize(end, length);
    }

    Ok(lengths)
}
