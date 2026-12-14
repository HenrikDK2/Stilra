use super::*;
use crate::stage::report::sha256;

#[test]
fn solid_png_preserves_bytes_across_the_deflate_block_boundary() {
    for (side, length, digest) in [
        (
            147,
            65042,
            "86e7adfc9d79fd1eb2c5df523be7cdc89191d9c2d22c68ff10b44d78f32b283b",
        ),
        (
            148,
            65933,
            "451c54ed96fe56e13d1a6e4903b6f458249b396e5e9b9ec8917ac97b4c8bb1dd",
        ),
    ] {
        let bytes = png([1, 2, 3], side);

        assert_eq!(bytes.len(), length);
        assert_eq!(sha256(&bytes), digest);
    }
}

#[test]
fn centers_step_by_a_tile() {
    assert_eq!(CENTER_X, 44);
    assert_eq!(center(0), 117);
    assert_eq!(center(1) - center(0), 52);
}
