//! Dynamic-Huffman deflate blocks.

use super::{
    bits::BitWriter,
    huffman::{code_lengths, codes},
    lz77::{Symbol, Token},
    tables::{DISTANCE_SYMBOLS, END_OF_BLOCK, LITERAL_SYMBOLS, distance_symbol, length_symbol},
};

const MAX_CODE_BITS: u8 = 15;
const MAX_HEADER_CODE_BITS: u8 = 7;

/// Order of the code-length code lengths in a block header.
const HEADER_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

const REPEAT_PREVIOUS: usize = 16;
const REPEAT_ZERO_SHORT: usize = 17;
const REPEAT_ZERO_LONG: usize = 18;

/// A code-length symbol with its extra bits.
struct HeaderSymbol {
    symbol: usize,
    extra: u32,
}

/// Appends one non-final block holding `tokens`.
pub(super) fn write_block(writer: &mut BitWriter, tokens: &[Token]) {
    let mut literal_frequencies = vec![0u32; LITERAL_SYMBOLS];
    let mut distance_frequencies = vec![0u32; DISTANCE_SYMBOLS];

    literal_frequencies[END_OF_BLOCK] = 1;

    for token in tokens {
        match token.symbol() {
            Symbol::Literal(byte) => literal_frequencies[byte as usize] += 1,
            Symbol::Match { length, distance } => {
                literal_frequencies[length_symbol(length).0] += 1;
                distance_frequencies[distance_symbol(distance).0] += 1;
            }
        }
    }

    let literal_lengths = code_lengths(&literal_frequencies, MAX_CODE_BITS);
    let distance_lengths = code_lengths(&distance_frequencies, MAX_CODE_BITS);

    write_header(writer, &literal_lengths, &distance_lengths);

    let literal_codes = codes(&literal_lengths);
    let distance_codes = codes(&distance_lengths);

    for token in tokens {
        match token.symbol() {
            Symbol::Literal(byte) => {
                let symbol = byte as usize;

                writer.put(
                    u32::from(literal_codes[symbol]),
                    u32::from(literal_lengths[symbol]),
                );
            }
            Symbol::Match { length, distance } => {
                let (symbol, extra_bits, extra) = length_symbol(length);

                writer.put(
                    u32::from(literal_codes[symbol]),
                    u32::from(literal_lengths[symbol]),
                );
                writer.put(extra, extra_bits);

                let (symbol, extra_bits, extra) = distance_symbol(distance);

                writer.put(
                    u32::from(distance_codes[symbol]),
                    u32::from(distance_lengths[symbol]),
                );
                writer.put(extra, extra_bits);
            }
        }
    }

    writer.put(
        u32::from(literal_codes[END_OF_BLOCK]),
        u32::from(literal_lengths[END_OF_BLOCK]),
    );
}

/// Block type bits and the code length tables of a dynamic block.
fn write_header(writer: &mut BitWriter, literal_lengths: &[u8], distance_lengths: &[u8]) {
    let literal_count = trimmed_len(literal_lengths, 257);
    let distance_count = trimmed_len(distance_lengths, 1);

    let mut all = literal_lengths[..literal_count].to_vec();

    all.extend_from_slice(&distance_lengths[..distance_count]);

    let symbols = run_length_encode(&all);
    let mut frequencies = vec![0u32; HEADER_ORDER.len()];

    for symbol in &symbols {
        frequencies[symbol.symbol] += 1;
    }

    let header_lengths = code_lengths(&frequencies, MAX_HEADER_CODE_BITS);
    let header_codes = codes(&header_lengths);
    let header_count = HEADER_ORDER
        .iter()
        .rposition(|&symbol| header_lengths[symbol] > 0)
        .map_or(4, |last| (last + 1).max(4));

    // BFINAL 0, BTYPE 2 (dynamic Huffman).
    writer.put(0, 1);
    writer.put(2, 2);
    writer.put((literal_count - 257) as u32, 5);
    writer.put((distance_count - 1) as u32, 5);
    writer.put((header_count - 4) as u32, 4);

    for &symbol in &HEADER_ORDER[..header_count] {
        writer.put(u32::from(header_lengths[symbol]), 3);
    }

    for symbol in &symbols {
        writer.put(
            u32::from(header_codes[symbol.symbol]),
            u32::from(header_lengths[symbol.symbol]),
        );

        match symbol.symbol {
            REPEAT_PREVIOUS => writer.put(symbol.extra, 2),
            REPEAT_ZERO_SHORT => writer.put(symbol.extra, 3),
            REPEAT_ZERO_LONG => writer.put(symbol.extra, 7),
            _ => {}
        }
    }
}

/// Length of `lengths` without trailing zeros, at least `minimum`.
fn trimmed_len(lengths: &[u8], minimum: usize) -> usize {
    lengths
        .iter()
        .rposition(|&length| length > 0)
        .map_or(minimum, |last| (last + 1).max(minimum))
}

/// Code lengths as header symbols, using the repeat codes for runs.
fn run_length_encode(lengths: &[u8]) -> Vec<HeaderSymbol> {
    let mut symbols = Vec::new();
    let mut index = 0;

    while index < lengths.len() {
        let value = lengths[index];
        let mut run = 1;

        while index + run < lengths.len() && lengths[index + run] == value {
            run += 1;
        }

        index += run;

        if value == 0 {
            push_zero_run(&mut symbols, run);
        } else {
            push_value_run(&mut symbols, value, run);
        }
    }

    symbols
}

fn push_zero_run(symbols: &mut Vec<HeaderSymbol>, mut run: usize) {
    while run >= 11 {
        let take = run.min(138);

        symbols.push(HeaderSymbol {
            symbol: REPEAT_ZERO_LONG,
            extra: (take - 11) as u32,
        });
        run -= take;
    }

    if run >= 3 {
        symbols.push(HeaderSymbol {
            symbol: REPEAT_ZERO_SHORT,
            extra: (run - 3) as u32,
        });
        run = 0;
    }

    for _ in 0..run {
        symbols.push(HeaderSymbol {
            symbol: 0,
            extra: 0,
        });
    }
}

fn push_value_run(symbols: &mut Vec<HeaderSymbol>, value: u8, run: usize) {
    symbols.push(HeaderSymbol {
        symbol: value as usize,
        extra: 0,
    });

    let mut repeats = run - 1;

    while repeats >= 3 {
        let take = repeats.min(6);

        symbols.push(HeaderSymbol {
            symbol: REPEAT_PREVIOUS,
            extra: (take - 3) as u32,
        });
        repeats -= take;
    }

    for _ in 0..repeats {
        symbols.push(HeaderSymbol {
            symbol: value as usize,
            extra: 0,
        });
    }
}
