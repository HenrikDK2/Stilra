use super::*;

fn message(kind: u16, body: Vec<u8>) -> Vec<u8> {
    let mut bytes = ((HEADER + body.len()) as u32).to_ne_bytes().to_vec();
    bytes.extend(kind.to_ne_bytes());
    bytes.extend([0; 10]);
    bytes.extend(body);
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
    bytes
}

fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
    let mut bytes = ((4 + value.len()) as u16).to_ne_bytes().to_vec();
    bytes.extend(kind.to_ne_bytes());
    bytes.extend(value);
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
    bytes
}

fn neighbor_body(family: u8, index: u32, state: u16, attributes: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![family, 0, 0, 0];
    body.extend(index.to_ne_bytes());
    body.extend(state.to_ne_bytes());
    body.extend([0, 0]);
    body.extend(attributes.concat());
    body
}

const MAC: [u8; 6] = [0x02, 0x12, 0x34, 0xb7, 0x2f, 0x2d];

#[test]
fn neighbor_dump_yields_v4_and_v6_entries_and_skips_incomplete_ones() {
    let v4 = neighbor_body(
        2,
        7,
        STALE,
        &[attribute(1, &[10, 1, 0, 45]), attribute(2, &MAC)],
    );
    let v6_dst = "fd00::2".parse::<Ipv6Addr>().unwrap().octets();
    let v6 = neighbor_body(
        10,
        7,
        REACHABLE,
        &[attribute(1, &v6_dst), attribute(2, &MAC)],
    );
    let incomplete = neighbor_body(2, 7, 0x01, &[attribute(1, &[10, 1, 0, 9])]);
    let odd_hardware = neighbor_body(
        2,
        7,
        STALE,
        &[attribute(1, &[10, 1, 0, 8]), attribute(2, &[1; 8])],
    );
    let mut dump = message(28, v4);
    dump.extend(message(28, v6));
    dump.extend(message(28, incomplete));
    dump.extend(message(28, odd_hardware));
    dump.extend(message(3, vec![0; 4]));
    let found = neighbors(&dump);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].ip, "10.1.0.45".parse::<IpAddr>().unwrap());
    assert_eq!(
        (found[0].index, found[0].state, found[0].mac),
        (7, STALE, MAC)
    );
    assert_eq!(found[1].ip, "fd00::2".parse::<IpAddr>().unwrap());
}

#[test]
fn wrong_address_width_for_the_family_is_dropped() {
    let short = neighbor_body(
        2,
        1,
        STALE,
        &[attribute(1, &[10, 1, 0]), attribute(2, &MAC)],
    );
    let long = neighbor_body(10, 1, STALE, &[attribute(1, &[0; 4]), attribute(2, &MAC)]);
    assert!(neighbors(&[message(28, short), message(28, long)].concat()).is_empty());
}

#[test]
fn truncated_or_lying_buffers_yield_the_good_prefix_only() {
    let good = message(
        28,
        neighbor_body(
            2,
            3,
            STALE,
            &[attribute(1, &[10, 0, 0, 1]), attribute(2, &MAC)],
        ),
    );
    let mut data = good.clone();
    data.extend(&good[..good.len() - 5]);
    assert_eq!(neighbors(&data).len(), 1);
    let mut lying = good.clone();
    lying[0..4].copy_from_slice(&u32::MAX.to_ne_bytes());
    assert!(neighbors(&lying).is_empty());
    let mut tiny = good.clone();
    tiny[0..4].copy_from_slice(&4u32.to_ne_bytes());
    assert!(neighbors(&tiny).is_empty());
    let mut zero_attribute = good;
    let at = zero_attribute.len() - 16;
    zero_attribute[at..at + 2].copy_from_slice(&0u16.to_ne_bytes());
    let _ = neighbors(&zero_attribute);
}

#[test]
fn every_prefix_of_a_dump_parses_without_panicking() {
    let dump = message(
        28,
        neighbor_body(
            2,
            3,
            STALE,
            &[attribute(1, &[10, 0, 0, 1]), attribute(2, &MAC)],
        ),
    );
    for end in 0..=dump.len() {
        let _ = neighbors(&dump[..end]);
        let _ = link_events(&dump[..end]);
    }
}

#[test]
fn link_events_carry_the_interface_name_and_address_events_the_index() {
    let mut link = vec![0, 0, 0, 0];
    link.extend(9u32.to_ne_bytes());
    link.extend([0; 8]);
    link.extend(attribute(3, b"ztabcdef12\0"));
    let mut address = vec![2, 24, 0, 0];
    address.extend(9u32.to_ne_bytes());
    let events = link_events(
        &[
            message(16, link.clone()),
            message(21, address),
            message(17, link),
            message(28, vec![0; 12]),
        ]
        .concat(),
    );
    assert_eq!(events.len(), 3);
    assert_eq!(
        events[0],
        LinkEvent {
            index: 9,
            name: Some("ztabcdef12".into())
        }
    );
    assert_eq!(
        events[1],
        LinkEvent {
            index: 9,
            name: None
        }
    );
    assert_eq!(events[2].name.as_deref(), Some("ztabcdef12"));
}

#[test]
fn invalid_utf8_interface_names_are_ignored() {
    let mut link = vec![0, 0, 0, 0];
    link.extend(1u32.to_ne_bytes());
    link.extend([0; 8]);
    link.extend(attribute(3, &[0xff, 0xfe, 0]));
    assert_eq!(link_events(&message(16, link))[0].name, None);
}
