//! Deterministic random edits of a valid input, driven by a seeded generator.

/// Small xorshift generator; the same seed always yields the same edits.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // Mix the seed so small seeds and zero still give a usable state.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;

        self.0
    }

    /// Value below `bound`; zero when `bound` is zero.
    pub fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }

        (self.next() % bound as u64) as usize
    }
}

/// Values that commonly break length and count fields.
const EXTREMES: [u64; 8] = [
    0,
    1,
    0x7F,
    0xFF,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFF,
    u64::MAX,
];

/// Applies one to three random edits to `bytes` and returns the result.
pub fn mutate(bytes: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let edits = 1 + rng.below(3);

    for _ in 0..edits {
        edit_once(&mut out, rng);
    }

    out
}

fn edit_once(out: &mut Vec<u8>, rng: &mut Rng) {
    match rng.below(7) {
        0 => truncate(out, rng),
        1 => flip_bytes(out, rng),
        2 => duplicate_range(out, rng),
        3 => extend_length_field(out, rng),
        4 => delete_range(out, rng),
        5 => insert_random(out, rng),
        _ => zero_range(out, rng),
    }
}

fn truncate(out: &mut Vec<u8>, rng: &mut Rng) {
    let keep = rng.below(out.len() + 1);
    out.truncate(keep);
}

fn flip_bytes(out: &mut [u8], rng: &mut Rng) {
    if out.is_empty() {
        return;
    }

    for _ in 0..1 + rng.below(4) {
        let index = rng.below(out.len());
        out[index] ^= 1 << rng.below(8);
    }
}

fn duplicate_range(out: &mut Vec<u8>, rng: &mut Rng) {
    if out.is_empty() {
        return;
    }

    let start = rng.below(out.len());
    let end = start + 1 + rng.below((out.len() - start).min(64));
    let copy = out[start..end].to_vec();
    let at = rng.below(out.len() + 1);
    out.splice(at..at, copy);
}

/// Overwrites a 1, 2, 4 or 8 byte field (either endianness) with an extreme.
fn extend_length_field(out: &mut [u8], rng: &mut Rng) {
    let width = 1 << rng.below(4);

    if out.len() < width {
        return;
    }

    let start = rng.below(out.len() - width + 1);
    let value = EXTREMES[rng.below(EXTREMES.len())];
    let little = value.to_le_bytes();
    let reversed = rng.below(2) == 0;

    for (offset, byte) in out[start..start + width].iter_mut().enumerate() {
        *byte = if reversed {
            little[width - 1 - offset]
        } else {
            little[offset]
        };
    }
}

fn delete_range(out: &mut Vec<u8>, rng: &mut Rng) {
    if out.is_empty() {
        return;
    }

    let start = rng.below(out.len());
    let end = start + 1 + rng.below((out.len() - start).min(32));
    out.drain(start..end);
}

fn insert_random(out: &mut Vec<u8>, rng: &mut Rng) {
    let at = rng.below(out.len() + 1);
    let count = 1 + rng.below(16);
    let noise: Vec<u8> = (0..count).map(|_| rng.next() as u8).collect();
    out.splice(at..at, noise);
}

fn zero_range(out: &mut [u8], rng: &mut Rng) {
    if out.is_empty() {
        return;
    }

    let start = rng.below(out.len());
    let end = start + 1 + rng.below((out.len() - start).min(16));
    out[start..end].fill(0);
}
