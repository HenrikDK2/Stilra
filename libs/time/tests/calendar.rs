use stilra_time::TimeZone;

#[test]
fn calendar_crosses_dst_and_week_year() {
    for (bytes, spring, before, after, autumn, repeated) in [
        (
            include_bytes!("zones/Copenhagen").as_slice(),
            1711846800,
            1,
            3,
            1729990800,
            2,
        ),
        (
            include_bytes!("zones/New_York").as_slice(),
            1710054000,
            1,
            3,
            1730613600,
            1,
        ),
        (
            include_bytes!("zones/Copenhagen").as_slice(),
            2531955600,
            1,
            3,
            2550704400,
            2,
        ),
        (
            include_bytes!("zones/New_York").as_slice(),
            2530767600,
            1,
            3,
            2551327200,
            1,
        ),
    ] {
        let zone = TimeZone::parse(bytes).unwrap();
        assert_eq!(zone.local_time(spring - 1).hour, before);
        assert_eq!(zone.next_minute(spring - 1), spring);
        assert_eq!(zone.local_time(spring).hour, after);
        assert_eq!(zone.local_time(autumn - 1).hour, repeated);
        assert_eq!(zone.local_time(autumn).hour, repeated);
    }
    let utc = TimeZone::parse(include_bytes!("zones/UTC")).unwrap();
    let date = utc.local_time(1609459200).date;
    assert_eq!(date.iso_week(), (2020, 53));
    assert_eq!(date.month_grid()[0][4], date);
}
