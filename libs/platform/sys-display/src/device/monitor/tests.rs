use super::*;

fn encode_ucred_cmsg(cred: Ucred) -> Vec<u8> {
    let message_len = CONTROL_HEADER_SIZE + size_of::<Ucred>();
    let mut control = vec![0u8; align(message_len)];
    control[0..8].copy_from_slice(&message_len.to_ne_bytes());
    control[8..12].copy_from_slice(&SOL_SOCKET.to_ne_bytes());
    control[12..16].copy_from_slice(&SCM_CREDENTIALS.to_ne_bytes());
    control[16..20].copy_from_slice(&cred.pid.to_ne_bytes());
    control[20..24].copy_from_slice(&cred.uid.to_ne_bytes());
    control[24..28].copy_from_slice(&cred.gid.to_ne_bytes());
    control
}

#[test]
fn rejects_unauthenticated_unprivileged_and_spoofed_udev_senders() {
    let valid_sender = NetlinkAddress {
        family: AF_NETLINK,
        padding: 0,
        port_id: 42,
        groups: UDEV_GROUP,
    };
    let valid_len = size_of::<NetlinkAddress>() as u32;
    let root = Ucred {
        pid: 1,
        uid: 0,
        gid: 0,
    };
    let unprivileged = Ucred {
        pid: 1234,
        uid: 1000,
        gid: 1000,
    };

    // Trusted root udev multicast accepted.
    assert!(is_trusted_udev_sender(
        &valid_sender,
        valid_len,
        Some(root),
        false
    ));

    // Absent credentials rejected.
    assert!(!is_trusted_udev_sender(
        &valid_sender,
        valid_len,
        None,
        false
    ));

    // Non-root sender rejected.
    assert!(!is_trusted_udev_sender(
        &valid_sender,
        valid_len,
        Some(unprivileged),
        false
    ));

    // Truncated control buffer rejected even with uid 0.
    assert!(!is_trusted_udev_sender(
        &valid_sender,
        valid_len,
        Some(root),
        true
    ));

    // Unicast / wrong multicast group rejected even with uid 0.
    assert!(!is_trusted_udev_sender(
        &NetlinkAddress {
            groups: 0,
            ..valid_sender
        },
        valid_len,
        Some(root),
        false
    ));

    // Wrong address family or truncated sender address rejected.
    assert!(!is_trusted_udev_sender(
        &NetlinkAddress {
            family: 0,
            ..valid_sender
        },
        valid_len,
        Some(root),
        false
    ));
    assert!(!is_trusted_udev_sender(
        &valid_sender,
        valid_len - 1,
        Some(root),
        false
    ));
}

#[test]
fn parses_valid_scm_credentials_and_rejects_malformed_control_data() {
    let cred = Ucred {
        pid: 77,
        uid: 1000,
        gid: 1000,
    };
    let encoded = encode_ucred_cmsg(cred);
    assert_eq!(parse_credentials(&encoded), Some(cred));

    // Empty and truncated control buffers yield None.
    assert_eq!(parse_credentials(&[]), None);
    assert_eq!(parse_credentials(&encoded[..CONTROL_HEADER_SIZE]), None);
    assert_eq!(
        parse_credentials(&encoded[..CONTROL_HEADER_SIZE + size_of::<Ucred>() - 1]),
        None
    );

    // Invalid cmsg_len smaller than header yields None.
    let mut bad_len = encoded.clone();
    bad_len[0..8].copy_from_slice(&4usize.to_ne_bytes());
    assert_eq!(parse_credentials(&bad_len), None);
}

#[test]
fn subscribe_enables_so_passcred_and_reads_quiet_socket() {
    let monitor = DrmMonitor::subscribe().unwrap();
    assert!(!monitor.changed().unwrap());
}
