use stilra_time::TimeZone;

#[test]
fn tzif_rejects_truncated_headers_blocks_and_oversized_counts() {
    const HEADER_LEN: usize = 44;
    const TRANSITION_COUNT: usize = 32;
    const TYPE_COUNT: usize = 36;
    let bytes = include_bytes!("zones/UTC");
    let mut second_header = [0; HEADER_LEN];
    second_header[..5].copy_from_slice(b"TZif2");
    second_header[TYPE_COUNT..TYPE_COUNT + 4].copy_from_slice(&1u32.to_be_bytes());
    let mut minimal = [&second_header[..], &second_header[..], &[0; 6]].concat();
    minimal[TYPE_COUNT..TYPE_COUNT + 4].fill(0);
    assert!(TimeZone::parse(&minimal).is_ok());

    for end in 0..minimal.len() {
        assert!(
            TimeZone::parse(&minimal[..end]).is_err(),
            "prefix length {end}"
        );
    }

    let mut oversized = bytes.to_vec();
    oversized[TRANSITION_COUNT..TRANSITION_COUNT + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(TimeZone::parse(&oversized).is_err());
    minimal.push(0xff);
    assert!(TimeZone::parse(&minimal).is_err());
}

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

#[test]
fn v4_reads_the_64_bit_offset_and_requires_complete_records() {
    let mut header = [0; 44];
    header[..5].copy_from_slice(b"TZif4");
    header[39] = 1;
    header[43] = 4;
    let mut bytes = [
        &header[..],
        b"\0\0\0\0\0\0UTC\0",
        &header,
        b"\0\0\x0e\x10\0\0CET\0",
    ]
    .concat();
    assert_eq!(TimeZone::parse(&bytes).unwrap().local_time(0).hour, 1);
    assert!(TimeZone::parse(&bytes[..bytes.len() - 1]).is_err());
    bytes[58] = b'5';
    assert!(TimeZone::parse(&bytes).is_err());
}
