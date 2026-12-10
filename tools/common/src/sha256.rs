//! SHA-256 (FIPS 180-4), for context manifests. No third-party crate for one digest.

const ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const START: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut words = [0u32; 64];
    let (chunks, _) = block.as_chunks::<4>();

    for (slot, chunk) in words.iter_mut().zip(chunks) {
        *slot = u32::from_be_bytes(*chunk);
    }

    for index in 16..64 {
        let early = words[index - 15];
        let late = words[index - 2];
        let low = early.rotate_right(7) ^ early.rotate_right(18) ^ (early >> 3);
        let high = late.rotate_right(17) ^ late.rotate_right(19) ^ (late >> 10);

        words[index] = words[index - 16]
            .wrapping_add(low)
            .wrapping_add(words[index - 7])
            .wrapping_add(high);
    }

    // Working registers a..h of the specification, in order.
    let mut reg = *state;

    for index in 0..64 {
        let (head, tail) = (reg[0], reg[4]);
        let sum1 = tail.rotate_right(6) ^ tail.rotate_right(11) ^ tail.rotate_right(25);
        let choose = (tail & reg[5]) ^ (!tail & reg[6]);
        let first = reg[7]
            .wrapping_add(sum1)
            .wrapping_add(choose)
            .wrapping_add(ROUNDS[index])
            .wrapping_add(words[index]);
        let sum0 = head.rotate_right(2) ^ head.rotate_right(13) ^ head.rotate_right(22);
        let majority = (head & reg[1]) ^ (head & reg[2]) ^ (reg[1] & reg[2]);

        reg = [
            first.wrapping_add(sum0.wrapping_add(majority)),
            reg[0],
            reg[1],
            reg[2],
            reg[3].wrapping_add(first),
            reg[4],
            reg[5],
            reg[6],
        ];
    }

    for (slot, value) in state.iter_mut().zip(reg) {
        *slot = slot.wrapping_add(value);
    }
}

/// Lowercase hex digest of `data`.
pub fn hex(data: &[u8]) -> String {
    let mut state = START;
    let mut padded = data.to_vec();

    padded.push(0x80);

    while padded.len() % 64 != 56 {
        padded.push(0);
    }

    padded.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        compress(&mut state, block);
    }

    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::hex;

    #[test]
    fn known_vectors() {
        assert_eq!(
            hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&[b'a'; 1000]),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }
}
