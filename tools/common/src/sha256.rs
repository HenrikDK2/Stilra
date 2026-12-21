//! SHA-256 for repository cache fingerprints and benchmark content checksums.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Incremental digest with a fixed pending block and no allocation until hexadecimal output.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0; 64],
            buffered: 0,
            length: 0,
        }
    }
}

impl Sha256 {
    pub fn update(&mut self, mut data: &[u8]) {
        self.length += data.len() as u64;

        if self.buffered != 0 {
            let take = (64 - self.buffered).min(data.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&data[..take]);
            self.buffered += take;
            data = &data[take..];

            if self.buffered < 64 {
                return;
            }

            compress(&mut self.state, &[self.buffer]);
            self.buffered = 0;
        }

        let (blocks, remainder) = data.as_chunks::<64>();

        compress(&mut self.state, blocks);
        self.buffer[..remainder.len()].copy_from_slice(remainder);
        self.buffered = remainder.len();
    }

    pub fn finish(mut self) -> [u8; 32] {
        self.buffer[self.buffered] = 0x80;
        self.buffer[self.buffered + 1..].fill(0);

        if self.buffered >= 56 {
            compress(&mut self.state, &[self.buffer]);
            self.buffer.fill(0);
        }

        self.buffer[56..].copy_from_slice(&(self.length * 8).to_be_bytes());
        compress(&mut self.state, &[self.buffer]);
        let mut out = [0; 32];

        for (chunk, word) in out.chunks_mut(4).zip(self.state) {
            chunk.copy_from_slice(&word.to_be_bytes());
        }

        out
    }

    pub fn hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);

        for byte in self.finish() {
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 15)]));
        }

        out
    }
}

/// SHA-256 of a complete input as lowercase hexadecimal.
pub fn sha256(data: &[u8]) -> String {
    let mut digest = Sha256::default();
    digest.update(data);
    digest.hex()
}

/// Compress whole blocks with the CPU's SHA instructions where it has them.
#[inline]
fn compress(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("sha")
        && is_x86_feature_detected!("ssse3")
        && is_x86_feature_detected!("sse4.1")
    {
        #[expect(unsafe_code, reason = "the caller proves the CPU features")]
        // SAFETY: the CPU has every feature `accelerated` is compiled for.
        unsafe {
            accelerated(state, blocks);
        }
        return;
    }

    for block in blocks {
        portable(state, block);
    }
}

/// SHA-NI keeps the working variables as (a, b, e, f) and (c, d, g, h) and does two rounds at once.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sha,ssse3,sse4.1")]
fn accelerated(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
    use std::arch::x86_64::{
        __m128i, _mm_add_epi32, _mm_alignr_epi8, _mm_extract_epi32, _mm_set_epi32,
        _mm_sha256msg1_epu32, _mm_sha256msg2_epu32, _mm_sha256rnds2_epu32, _mm_shuffle_epi32,
    };

    let from = state.map(u32::cast_signed);
    let mut abef = _mm_set_epi32(from[0], from[1], from[4], from[5]);
    let mut cdgh = _mm_set_epi32(from[2], from[3], from[6], from[7]);

    for block in blocks {
        let before = (abef, cdgh);
        let (words, _) = block.as_chunks::<4>();
        let four = |at: usize| -> __m128i {
            let [w0, w1, w2, w3] = [0, 1, 2, 3].map(|n| i32::from_be_bytes(words[at + n]));
            _mm_set_epi32(w3, w2, w1, w0)
        };
        let mut w = [four(0), four(4), four(8), four(12)];

        for (round, k) in K.as_chunks::<4>().0.iter().enumerate() {
            if round >= 4 {
                let sum = _mm_add_epi32(
                    _mm_sha256msg1_epu32(w[0], w[1]),
                    _mm_alignr_epi8::<4>(w[3], w[2]),
                );
                w = [w[1], w[2], w[3], _mm_sha256msg2_epu32(sum, w[3])];
            }

            let [k0, k1, k2, k3] = k.map(u32::cast_signed);
            let input = _mm_add_epi32(w[round.min(3)], _mm_set_epi32(k3, k2, k1, k0));
            cdgh = _mm_sha256rnds2_epu32(cdgh, abef, input);
            abef = _mm_sha256rnds2_epu32(abef, cdgh, _mm_shuffle_epi32::<0x0e>(input));
        }

        abef = _mm_add_epi32(abef, before.0);
        cdgh = _mm_add_epi32(cdgh, before.1);
    }

    *state = [
        _mm_extract_epi32::<3>(abef),
        _mm_extract_epi32::<2>(abef),
        _mm_extract_epi32::<3>(cdgh),
        _mm_extract_epi32::<2>(cdgh),
        _mm_extract_epi32::<1>(abef),
        _mm_extract_epi32::<0>(abef),
        _mm_extract_epi32::<1>(cdgh),
        _mm_extract_epi32::<0>(cdgh),
    ]
    .map(i32::cast_unsigned);
}

fn portable(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];

    for (index, chunk) in block.chunks(4).enumerate() {
        w[index] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }

    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    // Working variables a..h in order: v[0] = a ... v[7] = h.
    let mut v = *state;

    for (round, constant) in K.iter().enumerate() {
        let sigma1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
        let choice = (v[4] & v[5]) ^ (!v[4] & v[6]);
        let first = v[7]
            .wrapping_add(sigma1)
            .wrapping_add(choice)
            .wrapping_add(*constant)
            .wrapping_add(w[round]);
        let sigma0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
        let majority = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
        let second = sigma0.wrapping_add(majority);
        v = [
            first.wrapping_add(second),
            v[0],
            v[1],
            v[2],
            v[3].wrapping_add(first),
            v[4],
            v[5],
            v[6],
        ];
    }

    for (slot, value) in state.iter_mut().zip(v) {
        *slot = slot.wrapping_add(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_runs_of_blocks_match_the_portable_rounds() {
        let data: Vec<u8> = (0..64 * 9u32)
            .map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let (blocks, _) = data.as_chunks::<64>();
        let mut state = Sha256::default().state;

        for count in 0..=blocks.len() {
            let (mut all, mut each) = (state, state);
            compress(&mut all, &blocks[..count]);
            blocks[..count].iter().for_each(|b| portable(&mut each, b));
            assert_eq!(all, each, "{count} blocks");
            state = all;
        }
    }
}
