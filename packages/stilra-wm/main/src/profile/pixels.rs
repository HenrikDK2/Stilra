//! Lives in `wm_ops_base`.

pub(crate) use wm_ops_base::profile::pixels::scaling;

#[cfg(feature = "unit-tests")]
mod tests {
    use wm_ops_base::profile::pixels::pack_pair;

    #[stilra_unit::test]
    fn pack_pair_clamps_negative_values_without_corrupting_upper_bits() {
        assert_eq!(pack_pair((1920, -1)), 1920u64 << 16);
        assert_eq!(pack_pair((-5, 1080)), 1080);
        assert_eq!(
            pack_pair((100, 200)) << 32 | pack_pair((-1, -2)),
            (100u64 << 48) | (200u64 << 32)
        );
    }
}
