//! Shared zlib checksum for filtered PNG bands and TIFF inflation.
pub const ADLER_MODULUS: u32 = 65521;
/// Most bytes summed before the Adler-32 sums can overflow `u32`.
pub const ADLER_CHUNK: usize = 5552;

/// Running Adler-32 checksum.
pub struct Adler32 {
    sum: u32,
    sum_of_sums: u32,
}

impl Default for Adler32 {
    fn default() -> Self {
        Self::new()
    }
}
impl Adler32 {
    pub fn new() -> Self {
        Self {
            sum: 1,
            sum_of_sums: 0,
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(ADLER_CHUNK) {
            let (blocks, tail) = chunk.as_chunks::<16>();

            // Per block: each byte adds to `sum` once and to `sum_of_sums`
            // once for itself and every later byte, so weights run 16..=1.
            // Same totals as the byte loop below, in a vectorizable form.
            for block in blocks {
                let mut plain = 0;
                let mut weighted = 0;

                for (index, &byte) in block.iter().enumerate() {
                    plain += u32::from(byte);
                    weighted += (16 - index as u32) * u32::from(byte);
                }

                self.sum_of_sums += self.sum * 16 + weighted;
                self.sum += plain;
            }

            for &byte in tail {
                self.sum += u32::from(byte);
                self.sum_of_sums += self.sum;
            }

            self.sum %= ADLER_MODULUS;
            self.sum_of_sums %= ADLER_MODULUS;
        }
    }

    pub fn value(&self) -> u32 {
        (self.sum_of_sums << 16) | self.sum
    }
}
