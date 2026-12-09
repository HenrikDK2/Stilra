use super::*;

#[test]
fn unfilter_rejects_unknown_filter() {
    assert!(unfilter(&mut [0; 4], &[0; 4], 4, 5).is_err());
}
