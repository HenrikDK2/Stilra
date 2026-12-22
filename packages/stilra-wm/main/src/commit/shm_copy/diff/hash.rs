//! Portable XXH64-style row hashing fallback when hardware AES/VAES is unavailable.
const PRIME_1: u64 = 0x9E37_79B1_85EB_CA87;
const PRIME_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const PRIME_3: u64 = 0x1656_67B1_9E37_79F9;

const LANES: [u64; 4] = [
    PRIME_1.wrapping_add(PRIME_2),
    PRIME_2,
    0,
    PRIME_1.wrapping_neg(),
];

/// 64-bit hash of one row, four independent lanes of 8 bytes per step (the XXH64 round),
/// so the multiplies overlap and the pass runs at memory speed. Never `UNKNOWN`.
pub(crate) fn hash(row: &[u8]) -> u64 {
    let mut lanes = LANES;
    let (blocks, _) = row.as_chunks::<32>();

    for block in blocks {
        absorb(&mut lanes, block);
    }

    finish(lanes, row)
}

/// [`hash`] of two rows of one length at once: twice the independent multiply chains
/// keep the core busy while the next lines load (about 25% faster from memory).
pub(crate) fn hash_pair(first: &[u8], second: &[u8]) -> (u64, u64) {
    let (mut one, mut two) = (LANES, LANES);
    let (blocks_one, _) = first.as_chunks::<32>();
    let (blocks_two, _) = second.as_chunks::<32>();

    for (a, b) in blocks_one.iter().zip(blocks_two) {
        absorb(&mut one, a);
        absorb(&mut two, b);
    }

    (finish(one, first), finish(two, second))
}

#[inline(always)]
fn absorb(lanes: &mut [u64; 4], block: &[u8; 32]) {
    let (words, _) = block.as_chunks::<8>();

    for (lane, word) in lanes.iter_mut().zip(words) {
        *lane = lane
            .wrapping_add(u64::from_le_bytes(*word).wrapping_mul(PRIME_2))
            .rotate_left(31)
            .wrapping_mul(PRIME_1);
    }
}

fn finish(lanes: [u64; 4], row: &[u8]) -> u64 {
    let (_, tail) = row.as_chunks::<32>();
    let mut hash = lanes[0]
        .rotate_left(1)
        .wrapping_add(lanes[1].rotate_left(7))
        .wrapping_add(lanes[2].rotate_left(12))
        .wrapping_add(lanes[3].rotate_left(18))
        .wrapping_add(row.len() as u64);

    for byte in tail {
        hash = (hash ^ u64::from(*byte).wrapping_mul(PRIME_3))
            .rotate_left(11)
            .wrapping_mul(PRIME_1);
    }

    hash ^= hash >> 33;
    hash = hash.wrapping_mul(PRIME_2);
    hash ^= hash >> 29;
    hash = hash.wrapping_mul(PRIME_3);
    hash ^= hash >> 32;

    hash.max(1)
}
