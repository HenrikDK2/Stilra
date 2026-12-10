//! SHA-1 of a byte string (short content-free keys of paths and commands in the token ledger).

/// Lowercase hex digest of `data`.
pub fn hex(data: &[u8]) -> String {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut message = data.to_vec();
    let bits = (data.len() as u64) * 8;
    message.push(0x80);

    while message.len() % 64 != 56 {
        message.push(0);
    }

    message.extend_from_slice(&bits.to_be_bytes());

    for block in message.chunks(64) {
        let mut words = [0_u32; 80];

        for (index, chunk) in block.chunks(4).enumerate() {
            words[index] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }

        for index in 16..80 {
            let mixed = words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16];
            words[index] = mixed.rotate_left(1);
        }

        let [mut first, mut second, mut third, mut fourth, mut fifth] = state;

        for (index, word) in words.iter().enumerate() {
            let (mix, constant) = match index {
                0..=19 => ((second & third) | (!second & fourth), 0x5A82_7999),
                20..=39 => (second ^ third ^ fourth, 0x6ED9_EBA1),
                40..=59 => (
                    (second & third) | (second & fourth) | (third & fourth),
                    0x8F1B_BCDC,
                ),
                _ => (second ^ third ^ fourth, 0xCA62_C1D6_u32),
            };

            let next = first
                .rotate_left(5)
                .wrapping_add(mix)
                .wrapping_add(fifth)
                .wrapping_add(constant)
                .wrapping_add(*word);
            fifth = fourth;
            fourth = third;
            third = second.rotate_left(30);
            second = first;
            first = next;
        }

        for (slot, value) in state.iter_mut().zip([first, second, third, fourth, fifth]) {
            *slot = slot.wrapping_add(value);
        }
    }

    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_digests() {
        assert_eq!(super::hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            super::hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
}
