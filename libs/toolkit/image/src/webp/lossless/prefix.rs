use super::{Bits, Error, INVALID};

const ORDER: [usize; 19] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// Canonical codes grouped by length. A single-symbol tree consumes no bits.
pub(super) struct Tree {
    counts: [u16; 16],
    symbols: Box<[u16]>,
}

impl Tree {
    pub(super) fn read(bits: &mut Bits<'_>, alphabet: usize) -> Result<Self, Error> {
        if bits.read(1)? != 0 {
            let count = bits.read(1)? + 1;
            let wide = bits.read(1)?;
            let first = bits.read(if wide == 0 { 1 } else { 8 })?;
            let mut lengths = [0; 256];

            if first >= alphabet {
                return Err(INVALID);
            }

            lengths[first] = 1;

            if count == 2 {
                let second = bits.read(8)?;

                if second >= alphabet || second == first {
                    return Err(INVALID);
                }

                lengths[second] = 1;
            }

            return Self::from_lengths(&lengths);
        }

        let count = bits.read(4)? + 4;
        let mut lengths = [0; 19];

        for &symbol in &ORDER[..count] {
            lengths[symbol] = bits.read(3)? as u8;
        }

        let codes = Self::from_lengths(&lengths)?;

        let budget = if bits.read(1)? == 0 {
            alphabet
        } else {
            let width = bits.read(3)? * 2 + 2;
            bits.read(width)? + 2
        };

        if budget > alphabet {
            return Err(INVALID);
        }

        let mut lengths = [0; 2328];
        let mut index = 0;
        let mut previous = 8;

        for _ in 0..budget {
            if index == alphabet {
                break;
            }

            let (length, count) = match codes.symbol(bits)? {
                length @ 0..=15 => {
                    if length != 0 {
                        previous = length as u8;
                    }

                    (length as u8, 1)
                }
                16 => (previous, bits.read(2)? + 3),
                17 => (0, bits.read(3)? + 3),
                _ => (0, bits.read(7)? + 11),
            };

            lengths[..alphabet]
                .get_mut(index..index + count)
                .ok_or(INVALID)?
                .fill(length);
            index += count;
        }

        Self::from_lengths(&lengths[..alphabet])
    }

    fn from_lengths(lengths: &[u8]) -> Result<Self, Error> {
        let mut counts = [0; 16];

        for &length in lengths {
            counts[usize::from(length)] += 1;
        }

        let count = lengths.len() - usize::from(counts[0]);
        counts[0] = 0;
        let mut remaining = 1i32;
        let mut offsets = [0; 16];
        let mut offset = 0;

        for length in 1..16 {
            remaining = remaining * 2 - i32::from(counts[length]);
            offsets[length] = offset;
            offset += usize::from(counts[length]);

            if remaining < 0 {
                return Err(INVALID);
            }
        }

        if count == 0 || (count != 1 && remaining != 0) {
            return Err(INVALID);
        }

        let mut symbols = vec![0; count].into_boxed_slice();

        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                let offset = &mut offsets[usize::from(length)];
                symbols[*offset] = symbol as u16;
                *offset += 1;
            }
        }

        Ok(Self { counts, symbols })
    }

    pub(super) fn symbol(&self, bits: &mut Bits<'_>) -> Result<usize, Error> {
        if self.symbols.len() == 1 {
            return Ok(usize::from(self.symbols[0]));
        }

        let mut offset = 0;
        let mut code = 0;

        for &count in &self.counts[1..] {
            code = 2 * code + bits.read(1)?;
            let count = usize::from(count);

            if code < count {
                return Ok(usize::from(self.symbols[offset + code]));
            }

            code -= count;
            offset += count;
        }

        Err(INVALID)
    }

    pub(super) fn symbol_count(&self) -> usize {
        self.symbols.len()
    }
}
