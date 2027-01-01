//! What a greeter handoff may copy: the dumb buffer the plane last scanned out,
//! holding a whole, overlay-free picture. Anything less hands off black.

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::backend::kms::buffer::Record;

    #[stilra_unit::test]
    fn overlays_and_skipped_copies_end_whole_pictures() {
        let mut record = Record::default();
        let base = record.begin(false);
        assert!(!base, "a partial paint of an unknown buffer is not whole");
        let base = record.begin(true);
        record.end(base, true, false);
        assert!(record.whole);
        let base = record.begin(false);
        record.end(base, true, false);
        assert!(record.whole, "partial damage keeps a whole picture whole");
        for (complete, overlays) in [(false, false), (true, true)] {
            let base = record.begin(false);
            record.end(base, complete, overlays);
            assert!(!record.whole);
            let base = record.begin(false);
            record.end(base, true, false);
            assert!(!record.whole, "only a full repaint makes it whole again");
            let base = record.begin(true);
            record.end(base, true, false);
            assert!(record.whole);
        }
    }
}
