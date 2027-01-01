//! Best-effort EDID decoding: optional blocks never abort the base block.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn seal(block: &mut [u8]) {
    let sum = block[..127].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    block[127] = 0u8.wrapping_sub(sum);
}

fn base(revision: u8, extensions: u8) -> Vec<u8> {
    let mut base = vec![0u8; 128];
    base[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    base[8..10].copy_from_slice(&[0x04, 0x21]);
    base[18] = 1;
    base[19] = revision;
    base[126] = extensions;
    seal(&mut base);

    base
}

fn cta(offset: u8) -> Vec<u8> {
    let mut block = vec![0u8; 128];
    block[..3].copy_from_slice(&[0x02, 3, offset]);
    seal(&mut block);

    block
}

#[test]
fn bad_cta_block_keeps_the_base_block() {
    // Data block offset 200 is invalid.
    let mut bytes = base(4, 1);
    bytes.extend(cta(200));
    let caps = parse(&bytes).unwrap();
    assert!(caps.manufacturer.is_some());
}

#[test]
fn bad_extension_checksum_and_short_count_keep_the_base_block() {
    let mut bytes = base(4, 2);
    let mut bad = cta(4);
    bad[100] ^= 1;
    bytes.extend(bad);
    assert!(parse(&bytes).unwrap().manufacturer.is_some());
    assert!(parse(&bytes[..128]).unwrap().manufacturer.is_some());
}

#[test]
fn unparsable_base_still_errors() {
    assert!(parse(&[]).is_err());
    let mut bytes = base(4, 0);
    bytes[0] = 1;
    assert!(parse(&bytes).is_err());
}
