//! Huffman tables (ITU T.81 annex C) and the entropy-coded bit stream (F.2.2.5) of a
//! baseline scan.

use crate::Error;

/// Code bits resolved by one table lookup; longer codes take the canonical slow path.
const FAST_BITS: u32 = 9;
const MAX_CODE_LENGTH: usize = 16;
/// Zero bits that may be read past the end of the data.
const SLACK: u32 = 32;

/// One Huffman table in canonical form.
pub(super) struct Table {
    /// `length << 8 | symbol` per `FAST_BITS` prefix; 0 for codes longer than the prefix.
    fast: [u16; 1 << FAST_BITS],
    /// Largest code of each length, or -1 when the length has none.
    max_code: [i32; MAX_CODE_LENGTH + 1],
    /// Index into `symbols` minus the first code of each length.
    offset: [i32; MAX_CODE_LENGTH + 1],
    symbols: Vec<u8>,
}

impl Table {
    /// Builds a table from the 16 code counts and the symbols of one DHT entry.
    pub(super) fn new(counts: &[u8], symbols: &[u8]) -> Result<Table, Error> {
        let mut table = Table {
            fast: [0; 1 << FAST_BITS],
            max_code: [-1; MAX_CODE_LENGTH + 1],
            offset: [0; MAX_CODE_LENGTH + 1],
            symbols: symbols.to_vec(),
        };
        let (mut code, mut index) = (0i32, 0usize);

        for length in 1..=MAX_CODE_LENGTH {
            let count = usize::from(counts[length - 1]);
            table.offset[length] = index as i32 - code;

            for _ in 0..count {
                if code >= 1 << length {
                    return Err("invalid JPEG Huffman table");
                }

                if length as u32 <= FAST_BITS {
                    let spare = FAST_BITS - length as u32;
                    let first = (code as usize) << spare;
                    let entry = (length as u16) << 8 | u16::from(symbols[index]);
                    table.fast[first..first + (1 << spare)].fill(entry);
                }

                code += 1;
                index += 1;
            }

            if count > 0 {
                table.max_code[length] = code - 1;
            }

            code <<= 1;
        }

        Ok(table)
    }
}

/// Bits of the entropy-coded segment, most significant first, with stuffed zero bytes removed.
/// Past a marker or the end it feeds zero bits and counts them, so overruns are detected.
pub(super) struct Bits<'a> {
    data: &'a [u8],
    position: usize,
    /// Valid bits, left aligned.
    buffer: u64,
    count: u32,
    /// Zero bytes fed after the data ended.
    padding: u32,
}

impl<'a> Bits<'a> {
    pub(super) fn new(data: &'a [u8]) -> Bits<'a> {
        Bits {
            data,
            position: 0,
            buffer: 0,
            count: 0,
            padding: 0,
        }
    }

    fn refill(&mut self) {
        // Four bytes at once while none can be a marker or a stuffed 0xFF.
        if self.count <= 32
            && let Some(word) = self.data.get(self.position..self.position + 4)
            && !word.contains(&0xff)
        {
            let word = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
            self.buffer |= u64::from(word) << (32 - self.count);
            self.count += 32;
            self.position += 4;
        }

        while self.count <= 56 {
            let byte = match self.data.get(self.position) {
                Some(&byte) if byte != 0xff => {
                    self.position += 1;
                    byte
                }
                Some(_) if self.padding == 0 && self.data.get(self.position + 1) == Some(&0) => {
                    self.position += 2;
                    0xff
                }
                _ => {
                    self.padding += 1;
                    0
                }
            };

            self.buffer |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    /// Makes at least 32 bits available: one code plus one magnitude.
    pub(super) fn ensure(&mut self) {
        if self.count < 32 {
            self.refill();
        }
    }

    fn consume(&mut self, length: u32) {
        self.buffer <<= length;
        self.count -= length;
    }

    /// `true` once the zero bits read past the data exceed `SLACK`: a few lost tail bytes are
    /// tolerated like the full decode does, a truncated file is not.
    pub(super) fn overrun(&self) -> bool {
        self.padding * 8 > self.count + SLACK
    }

    /// Decodes one Huffman symbol; call [`Bits::ensure`] first.
    pub(super) fn symbol(&mut self, table: &Table) -> Result<u8, Error> {
        let entry = table.fast[(self.buffer >> (64 - FAST_BITS)) as usize];

        if entry != 0 {
            self.consume(u32::from(entry >> 8));
            return Ok(entry as u8);
        }

        for length in FAST_BITS as usize + 1..=MAX_CODE_LENGTH {
            let code = (self.buffer >> (64 - length)) as i32;

            if code <= table.max_code[length] {
                self.consume(length as u32);
                let index = (table.offset[length] + code) as usize;
                return table.symbols.get(index).copied().ok_or("invalid JPEG code");
            }
        }

        Err("invalid JPEG code")
    }

    /// Reads a `size`-bit magnitude (1..=16) and extends its sign (F.2.2.1); call
    /// [`Bits::ensure`] first.
    pub(super) fn value(&mut self, size: u8) -> i32 {
        let size = u32::from(size);
        let raw = (self.buffer >> (64 - size)) as i32;
        self.consume(size);
        let negative = i32::from(raw < 1 << (size - 1));
        raw - negative * ((1 << size) - 1)
    }

    /// Drops a `size`-bit magnitude that is not needed.
    pub(super) fn skip(&mut self, size: u8) {
        self.consume(u32::from(size));
    }

    /// Skips to the restart marker that must follow a restart interval and past it.
    pub(super) fn restart(&mut self) -> Result<(), Error> {
        if self.overrun() {
            return Err("truncated JPEG");
        }

        (self.buffer, self.count, self.padding) = (0, 0, 0);

        while let Some(&byte) = self.data.get(self.position) {
            match self.data.get(self.position + 1) {
                Some(0xd0..=0xd7) if byte == 0xff => {
                    self.position += 2;
                    return Ok(());
                }
                Some(&next) if byte == 0xff && next != 0 && next != 0xff => break,
                _ => self.position += 1,
            }
        }

        Err("missing JPEG restart marker")
    }
}
