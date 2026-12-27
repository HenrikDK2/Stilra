//! TIFF LZW: MSB-first codes of 9 to 12 bits with "early change" width growth.

use crate::Error;

const CLEAR: u16 = 256;
const END: u16 = 257;
const FIRST_FREE: usize = 258;
const MAX_CODES: usize = 4096;
const MAX_WIDTH: u32 = 12;

struct Table {
    prefix: [u16; MAX_CODES],
    suffix: [u8; MAX_CODES],
    first: [u8; MAX_CODES],
    length: [u16; MAX_CODES],
    len: usize,
}

impl Table {
    fn new() -> Box<Self> {
        let mut table = Box::new(Self {
            prefix: [0; MAX_CODES],
            suffix: [0; MAX_CODES],
            first: [0; MAX_CODES],
            length: [1; MAX_CODES],
            len: FIRST_FREE,
        });

        for byte in 0..=255u8 {
            table.suffix[usize::from(byte)] = byte;
            table.first[usize::from(byte)] = byte;
        }

        table
    }

    fn add(&mut self, prefix: u16, suffix: u8) {
        if self.len < MAX_CODES {
            self.prefix[self.len] = prefix;
            self.suffix[self.len] = suffix;
            self.first[self.len] = self.first[usize::from(prefix)];
            self.length[self.len] = self.length[usize::from(prefix)] + 1;
            self.len += 1;
        }
    }

    /// Appends the string for `code`, which must be below `len`.
    fn emit(&self, code: u16, output: &mut Vec<u8>) {
        let length = usize::from(self.length[usize::from(code)]);
        let start = output.len();
        output.resize(start + length, 0);

        let mut code = usize::from(code);

        for slot in output[start..].iter_mut().rev() {
            *slot = self.suffix[code];
            code = usize::from(self.prefix[code]);
        }
    }
}

/// Decodes up to `expected` bytes; stops at the end code or the end of input.
pub fn decode(input: &[u8], expected: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::with_capacity(super::compress::capacity(input, expected));
    let mut table = Table::new();
    let mut previous = None;
    let mut width = 9;
    let mut accumulator = 0u32;
    let mut held = 0;
    let mut bytes = input.iter();

    while output.len() < expected {
        while held < width {
            let Some(&byte) = bytes.next() else {
                output.truncate(expected);
                return Ok(output);
            };

            accumulator = accumulator << 8 | u32::from(byte);
            held += 8;
        }

        held -= width;
        let code = ((accumulator >> held) & ((1 << width) - 1)) as u16;

        match code {
            CLEAR => {
                table.len = FIRST_FREE;
                width = 9;
                previous = None;
                continue;
            }
            END => break,
            _ => {}
        }

        match previous {
            None if code > 255 => return Err("invalid lzw code"),
            None => table.emit(code, &mut output),
            Some(before) => {
                if usize::from(code) < table.len {
                    table.add(before, table.first[usize::from(code)]);
                    table.emit(code, &mut output);
                } else if usize::from(code) == table.len {
                    table.add(before, table.first[usize::from(before)]);
                    table.emit(code, &mut output);
                } else {
                    return Err("invalid lzw code");
                }
            }
        }

        previous = Some(code);

        if table.len + 1 >= 1 << width && width < MAX_WIDTH {
            width += 1;
        }
    }

    output.truncate(expected);

    Ok(output)
}
