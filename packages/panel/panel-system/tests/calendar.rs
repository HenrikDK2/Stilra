use panel_system::clock::Clock;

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
        let clock = Clock::parse(bytes).unwrap();
        assert_eq!(clock.local(spring - 1).hour, before);
        assert_eq!(clock.next_minute(spring - 1), spring);
        assert_eq!(clock.local(spring).hour, after);
        assert_eq!(clock.local(autumn - 1).hour, repeated);
        assert_eq!(clock.local(autumn).hour, repeated);
    }
    let utc = Clock::parse(include_bytes!("zones/UTC")).unwrap();
    let date = utc.local(1609459200).date;
    assert_eq!(date.iso_week(), (2020, 53));
    assert_eq!(date.month_grid()[0][4], date);
}
