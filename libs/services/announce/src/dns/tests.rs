use super::*;

fn name(labels: &[&str]) -> Vec<u8> {
    let mut bytes = vec![];
    for label in labels {
        bytes.push(label.len() as u8);
        bytes.extend(label.as_bytes());
    }
    bytes.push(0);
    bytes
}

/// A response to one PTR question with the given answers (owner is a pointer
/// to the question; targets are literal or a pointer back into the message).
fn response(id: u16, flags: u16, question: &[&str], answers: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = id.to_be_bytes().to_vec();
    bytes.extend(flags.to_be_bytes());
    bytes.extend([0, 1]);
    bytes.extend((answers.len() as u16).to_be_bytes());
    bytes.extend([0; 4]);
    bytes.extend(name(question));
    bytes.extend([0, 12, 0, 1]);
    for target in answers {
        bytes.extend([0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 120]);
        bytes.extend((target.len() as u16).to_be_bytes());
        bytes.extend(target);
    }
    bytes
}

#[test]
fn reverse_names_follow_the_arpa_conventions() {
    assert_eq!(
        reverse_name("10.1.0.45".parse().unwrap()),
        "45.0.1.10.in-addr.arpa"
    );
    let v6 = reverse_name("fd00::2".parse().unwrap());
    assert!(v6.starts_with("2.0.0.0.0.0.0.0."), "{v6}");
    assert!(v6.ends_with("0.0.d.f.ip6.arpa"), "{v6}");
    assert_eq!(v6.split('.').count(), 32 + 2);
}

#[test]
fn a_question_is_one_ptr_query_and_refuses_bad_names() {
    let bytes = question(&Query {
        id: 0xbeef,
        name: "_smb._tcp.local".into(),
        recursion: false,
    })
    .unwrap();
    assert_eq!(&bytes[..4], [0xbe, 0xef, 0, 0]);
    assert_eq!(&bytes[4..6], [0, 1]);
    assert_eq!(&bytes[12..17], [4, b'_', b's', b'm', b'b']);
    assert_eq!(&bytes[bytes.len() - 4..], [0, 12, 0, 1]);
    let recursive = question(&Query {
        id: 1,
        name: "a.b".into(),
        recursion: true,
    })
    .unwrap();
    assert_eq!(recursive[2], 1);
    for bad in ["", "a..b", &"x".repeat(64)] {
        let query = Query {
            id: 1,
            name: bad.into(),
            recursion: false,
        };
        assert!(question(&query).is_none(), "{bad:?}");
    }
}

#[test]
fn ptr_answers_decode_literal_and_compressed_targets() {
    let literal = name(&["Ann's MacBook Pro", "_device-info", "_tcp", "local"]);
    let reply = response(7, 0x8400, &["_device-info", "_tcp", "local"], &[literal]);
    let targets = ptr_targets(&reply, 7);
    assert_eq!(
        targets,
        [["Ann's MacBook Pro", "_device-info", "_tcp", "local"]]
    );

    // "host" followed by a pointer to the question's "local" label.
    let mut compressed = vec![4];
    compressed.extend(b"host");
    compressed.extend([0xc0, 14]);
    let reply = response(7, 0x8400, &["x", "local"], &[compressed]);
    assert_eq!(ptr_targets(&reply, 7), [["host", "local"]]);
}

#[test]
fn responses_that_do_not_match_are_ignored() {
    let target = name(&["host", "local"]);
    let good = response(7, 0x8400, &["q", "local"], std::slice::from_ref(&target));
    assert_eq!(ptr_targets(&good, 7).len(), 1);
    assert!(ptr_targets(&good, 8).is_empty(), "other transaction");
    assert!(
        ptr_targets(
            &response(7, 0x0400, &["q"], std::slice::from_ref(&target)),
            7
        )
        .is_empty(),
        "a query"
    );
    assert!(
        ptr_targets(
            &response(7, 0x8403, &["q"], std::slice::from_ref(&target)),
            7
        )
        .is_empty(),
        "NXDOMAIN"
    );
    assert!(
        ptr_targets(&response(7, 0x8600, &["q"], &[target]), 7).is_empty(),
        "truncated"
    );
}

#[test]
fn short_rdata_that_overruns_declared_length_is_rejected() {
    let target = name(&["host", "local"]);
    let mut reply = response(7, 0x8400, &["q", "local"], &[target]);
    // Shrink the declared RDATA length by 2 bytes so the PTR name spills past RDATA.
    let rdlen_offset = reply.len() - name(&["host", "local"]).len() - 2;
    let orig = u16::from_be_bytes([reply[rdlen_offset], reply[rdlen_offset + 1]]);
    let short = (orig - 2).to_be_bytes();
    reply[rdlen_offset] = short[0];
    reply[rdlen_offset + 1] = short[1];
    assert!(ptr_targets(&reply, 7).is_empty());
}

#[test]
fn compression_loops_forward_pointers_and_overlong_names_are_rejected() {
    // Pointer to itself.
    let mut loopy = response(7, 0x8400, &["q"], &[vec![0xc0, 0]]);
    let target_at = loopy.len() - 2;
    loopy[target_at + 1] = target_at as u8;
    assert!(ptr_targets(&loopy, 7).is_empty());
    // Pointer forward.
    let mut forward = response(7, 0x8400, &["q"], &[vec![0xc0, 0]]);
    let at = forward.len() - 1;
    forward[at] = 200;
    assert!(ptr_targets(&forward, 7).is_empty());
    // Name longer than 255 bytes.
    let long: Vec<String> = (0..6).map(|_| "x".repeat(60)).collect();
    let refs: Vec<&str> = long.iter().map(String::as_str).collect();
    assert!(ptr_targets(&response(7, 0x8400, &["q"], &[name(&refs)]), 7).is_empty());
    // Reserved label types.
    assert!(ptr_targets(&response(7, 0x8400, &["q"], &[vec![0x80, 0]]), 7).is_empty());
}

#[test]
fn every_prefix_and_random_corruption_parses_without_panicking() {
    let reply = response(
        7,
        0x8400,
        &["_smb", "_tcp", "local"],
        &[
            name(&["Ann", "_smb", "_tcp", "local"]),
            name(&["Bob", "_smb", "_tcp", "local"]),
        ],
    );
    for end in 0..=reply.len() {
        let _ = ptr_targets(&reply[..end], 7);
    }
    let mut seed = 0x1234_5678u32;
    for _ in 0..4000 {
        let mut copy = reply.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let at = (seed >> 8) as usize % copy.len();
            copy[at] = (seed >> 24) as u8;
        }
        let _ = ptr_targets(&copy, 7);
    }
}
