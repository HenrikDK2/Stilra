use super::*;

/// Adler-32 as defined in RFC 1950, one byte at a time.
fn reference(bytes: &[u8]) -> u32 {
    let (mut sum, mut sum_of_sums) = (1u64, 0u64);

    for &byte in bytes {
        sum = (sum + u64::from(byte)) % u64::from(ADLER_MODULUS);
        sum_of_sums = (sum_of_sums + sum) % u64::from(ADLER_MODULUS);
    }

    ((sum_of_sums << 16) | sum) as u32
}

fn checksum(parts: &[&[u8]]) -> u32 {
    let mut adler = Adler32::new();

    for part in parts {
        adler.update(part);
    }

    adler.value()
}

#[test]
fn adler32_known_values() {
    assert_eq!(checksum(&[]), 1);
    assert_eq!(checksum(&[b"Wikipedia"]), 0x11E6_0398);
}

#[test]
fn adler32_matches_reference_at_block_and_chunk_edges() {
    // All-0xFF input drives both sums to their largest values per chunk.
    let full = vec![0xFF; 3 * ADLER_CHUNK + 17];
    let mixed: Vec<u8> = (0..full.len()).map(|i| (i * 31 + i / 7) as u8).collect();

    for bytes in [&full, &mixed] {
        for len in [
            15,
            16,
            17,
            ADLER_CHUNK - 1,
            ADLER_CHUNK,
            ADLER_CHUNK + 1,
            bytes.len(),
        ] {
            let data = &bytes[..len];
            assert_eq!(checksum(&[data]), reference(data), "len {len}");

            let (head, tail) = data.split_at(len / 3);
            assert_eq!(checksum(&[head, tail]), reference(data), "split len {len}");
        }
    }
}
