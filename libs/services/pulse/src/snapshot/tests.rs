use super::{Endpoint, volume_raw};

fn endpoint(volume: &[u32]) -> Endpoint {
    Endpoint {
        index: 0,
        name: String::new(),
        label: String::new(),
        muted: false,
        volume: volume.to_vec(),
        icon: None,
    }
}

#[test]
fn every_written_percent_reads_back_unchanged() {
    for percent in 0..=150 {
        let raw = volume_raw(percent);
        assert_eq!(endpoint(&[raw]).percent(), percent);
        // Other mixers round up instead.
        assert_eq!(endpoint(&[raw + 1]).percent(), percent);
    }
}

#[test]
fn unbalanced_channels_read_as_the_loudest() {
    let endpoint = endpoint(&[volume_raw(20), volume_raw(80)]);
    assert_eq!((endpoint.level(), endpoint.percent()), (volume_raw(80), 80));
}

#[test]
fn hostile_and_missing_levels_stay_in_range() {
    assert_eq!(endpoint(&[u32::MAX]).percent(), u16::MAX);
    assert_eq!(endpoint(&[]).percent(), 0);
}
