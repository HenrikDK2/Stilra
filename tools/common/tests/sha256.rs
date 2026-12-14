use stilra_tool_common::sha256::{Sha256, sha256};

#[test]
fn known_vectors() {
    for (input, expected) in [
        (
            Vec::new(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc".to_vec(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            vec![b'a'; 1000],
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3",
        ),
        (
            vec![b'a'; 1_000_000],
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ] {
        assert_eq!(sha256(&input), expected);
    }
}

#[test]
fn padding_and_chunk_boundaries_match_independent_digests() {
    // Python hashlib reference hashes for bytes (index * 17 + 3) modulo 256.
    for (length, expected) in [
        (
            0,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            1,
            "084fed08b978af4d7d196a7446a86b58009e636b611db16211b65a9aadff29c5",
        ),
        (
            55,
            "c40dbcd18dfdb34a5c52a791f09286986b5e9d61f867278c03adda227684e897",
        ),
        (
            56,
            "ca6c4804e2170c368f94d2da606adf4552eb0b1d35bc2ad1dc12887627a028eb",
        ),
        (
            63,
            "7f963102afccacb03458e0e3ee8f51a234359aed99cb7ebfd33d5e47a095fcba",
        ),
        (
            64,
            "30a1b375b49e0f1d5e00b6868bbfd471cbe5387806456cc11fd153c689bfe747",
        ),
        (
            65,
            "ce4c5c9097270aaca5630ec6ca4b48c145a1bb24462589a0ec3f69cd5c9b2a5c",
        ),
        (
            119,
            "c9b7b15a882bf470dc6a27daf5486f9222f0ec5193069462d1ae5d729bbcc3eb",
        ),
        (
            120,
            "53416ddca73fa04063bbedf24baf10637cde9f47c447586231115c0cc944645d",
        ),
        (
            127,
            "fc7d260501b641289fe7df7d943df65d93c782f2f3a1e2a4e69c6f763d88f8c5",
        ),
        (
            128,
            "5a878aab98a988c5479b48c00d8e2bef988c946dc648583ffe7ac598d76bacd5",
        ),
        (
            129,
            "a1253e220a0a60177ba22d6f1ae079f6b8f0b8fa598b0adc1390b0d7c81756fa",
        ),
        (
            255,
            "d990656c560f084c02cff84fb818505172b37d27a9c5c5531c26dc453199df82",
        ),
        (
            256,
            "a15c31ac66d64c42626322653083309abb46d605813c04494a1835c6d9170c76",
        ),
        (
            257,
            "fa0aee61a053432dc0346f68728b23d05c089e03765ddb97c8c8abc9620b906e",
        ),
        (
            4096,
            "f1a9116e64d5ce92231de69558afad42a650a9ee7ad481813ef824d649784ded",
        ),
    ] {
        let input: Vec<u8> = (0..length).map(|index| (index * 17 + 3) as u8).collect();
        assert_eq!(sha256(&input), expected, "whole input: {length}");

        for chunk_size in [1, 7, 55, 56, 63, 64, 65, 127, 128, 129, 4096] {
            let mut digest = Sha256::default();

            for chunk in input.chunks(chunk_size) {
                digest.update(chunk);
                digest.update(&[]);
            }

            assert_eq!(
                digest.hex(),
                expected,
                "length {length}, chunks {chunk_size}"
            );
        }
    }
}

#[test]
fn cloning_preserves_independent_pending_blocks_and_raw_digest() {
    let input: Vec<u8> = (0..129).collect();

    for split in 0..=input.len() {
        let mut prefix = Sha256::default();
        prefix.update(&input[..split]);
        let before = prefix.clone().finish();
        let mut whole = prefix.clone();
        whole.update(&input[split..]);
        assert_eq!(
            whole.hex(),
            "5099c6a56203f9687f7d33f4bfdf576d31dc91f6b695ecea38b2770c87631135"
        );
        assert_eq!(prefix.finish(), before);
    }

    let mut abc = Sha256::default();
    abc.update(b"abc");
    assert_eq!(
        abc.finish(),
        [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ]
    );
}
