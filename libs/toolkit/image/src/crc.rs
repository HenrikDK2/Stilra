//! CRC-32 as used by PNG chunks.

const POLYNOMIAL: u32 = 0xedb8_8320;
/// Bytes folded in per step.
const STEP: usize = 16;
/// `TABLES[n][byte]` is the register after `byte` and then `n` zero bytes, so the bytes
/// of one step are looked up independently.
static TABLES: [[u32; 256]; STEP] = tables();

const fn tables() -> [[u32; 256]; STEP] {
    let mut tables = [[0; 256]; STEP];
    let mut index = 0;

    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;

        while bit < 8 {
            value = (value >> 1) ^ (POLYNOMIAL & 0u32.wrapping_sub(value & 1));
            bit += 1;
        }

        tables[0][index] = value;
        index += 1;
    }

    let mut zeros = 1;

    while zeros < STEP {
        index = 0;

        while index < 256 {
            let value = tables[zeros - 1][index];
            tables[zeros][index] = (value >> 8) ^ tables[0][(value & 0xff) as usize];
            index += 1;
        }

        zeros += 1;
    }

    tables
}

/// CRC-32 of `bytes` as stored in a PNG chunk.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let (steps, rest) = bytes.as_chunks::<STEP>();
    let register = steps.iter().fold(!0u32, |register, step| {
        let mut step = *step;

        for (byte, old) in step.iter_mut().zip(register.to_le_bytes()) {
            *byte ^= old;
        }

        step.iter()
            .zip(TABLES.iter().rev())
            .fold(0, |next, (&byte, table)| next ^ table[usize::from(byte)])
    });

    !bytewise(register, rest)
}

fn bytewise(register: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(register, |register, byte| {
        (register >> 8) ^ TABLES[0][usize::from(register as u8 ^ byte)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn wide_steps_match_one_byte_at_a_time() {
        let mut state = 0x9e37_79b9u32;
        let bytes: Vec<u8> = (0..4096 + 17)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();

        for offset in [0, 1, 3, 8, 15, 17] {
            for length in 0..=4096 {
                let part = &bytes[offset..offset + length];
                assert_eq!(crc32(part), !bytewise(!0, part), "{offset}+{length}");
            }
        }
    }
}
