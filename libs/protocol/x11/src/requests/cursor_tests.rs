use super::*;

fn info(id: u32, depth: u8, shifts: [u16; 4]) -> Vec<u8> {
    let mut bytes = id.to_le_bytes().to_vec();
    bytes.extend([PICT_TYPE_DIRECT, depth, 0, 0]);

    for shift in shifts {
        bytes.extend(shift.to_le_bytes());
        bytes.extend(0xffu16.to_le_bytes());
    }

    bytes.extend([0; 4]);

    bytes
}

#[test]
fn finds_the_argb_format_among_others() {
    let mut reply = vec![0; 32];
    reply[8..12].copy_from_slice(&3u32.to_le_bytes());
    reply.extend(info(1, 24, [16, 8, 0, 0]));
    reply.extend(info(2, 32, [0, 8, 16, 24]));
    reply.extend(info(3, 32, [16, 8, 0, 24]));

    assert_eq!(argb32_format(&reply), Some(3));
    assert_eq!(argb32_format(&reply[..40]), None);
}

#[test]
fn malformed_huge_count_returns_immediately_without_spinning() {
    let mut reply = vec![0; 32];
    reply[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    let start = std::time::Instant::now();
    assert_eq!(argb32_format(&reply), None);
    assert!(
        start.elapsed() < std::time::Duration::from_millis(50),
        "argb32_format spun on huge count: {:?}",
        start.elapsed()
    );
}

#[test]
fn short_empty_zero_count_and_truncated_replies_return_none() {
    assert_eq!(argb32_format(&[]), None);
    assert_eq!(argb32_format(&[0; 31]), None);

    let mut zero_count = vec![0; 32];
    zero_count.extend(info(7, 32, [16, 8, 0, 24]));
    assert_eq!(argb32_format(&zero_count), None);

    let mut truncated = vec![0; 32];
    truncated[8..12].copy_from_slice(&1u32.to_le_bytes());
    truncated.extend(&info(7, 32, [16, 8, 0, 24])[..PICT_FORMAT_INFO_LEN - 1]);
    assert_eq!(argb32_format(&truncated), None);
}

#[test]
fn oversized_create_argb_pixmap_queues_no_requests() {
    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut conn = Connection::new(client, None).unwrap();
    conn.tx.clear();
    conn.setup = Some(Setup {
        resource_base: 0x0020_0000,
        resource_mask: 0x001f_ffff,
        max_request_words: 16,
        screens: Vec::new(),
    });

    let pixels = vec![0xff00_0000; 16];
    assert!(conn.create_argb_pixmap((1, 2), 3, (4, 4), &pixels).is_err());
    assert!(conn.tx.is_empty());
}
