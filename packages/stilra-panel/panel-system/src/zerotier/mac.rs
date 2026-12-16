//! A ZeroTier virtual MAC is a function of the network ID and the node ID
//! (`MAC::fromAddress` upstream), so a neighbor-cache MAC names its device.
//! Reading the table needs no token and proves the device is on that network.

pub(super) fn network(id: &str) -> Option<u64> {
    super::valid_id(id).then(|| u64::from_str_radix(id, 16).ok())?
}

pub(super) fn node_text(node: u64) -> String {
    format!("{node:010x}")
}

/// Locally administered unicast octet derived from the network, avoiding the
/// 0x52 prefix that KVM and libvirt use.
fn first_octet(network: u64) -> u8 {
    let octet = (network & 0xfe) as u8 | 0x02;
    if octet == 0x52 { 0x32 } else { octet }
}

/// XOR mask applied to the low 40 bits, from network bits 8..48.
fn mask(network: u64) -> u64 {
    let b = |shift: u32| (network >> shift) & 0xff;
    (b(8) << 32) | (b(16) << 24) | (b(24) << 16) | (b(32) << 8) | b(40)
}

#[cfg(test)]
pub(super) fn mac_of(node: u64, network: u64) -> [u8; 6] {
    let value = (u64::from(first_octet(network)) << 40) | (node & 0xff_ffff_ffff);
    (value ^ mask(network)).to_be_bytes()[2..]
        .try_into()
        .unwrap()
}

/// None unless the first octet matches this network. Devices bridged behind a
/// member, and non-ZeroTier neighbors, fail that check and are never listed.
pub(super) fn node_of(mac: [u8; 6], network: u64) -> Option<u64> {
    if mac[0] != first_octet(network) {
        return None;
    }
    let low = u64::from_be_bytes([0, 0, 0, mac[1], mac[2], mac[3], mac[4], mac[5]]);
    let node = low ^ mask(network);
    // A member's address is never zero or in the reserved 0xff range.
    (node != 0 && node >> 32 != 0xff).then_some(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from node/MAC.hpp with an independent implementation.
    const VECTORS: [(u64, u64, [u8; 6]); 5] = [
        (
            0x8056c2e21c000001,
            0x1234abcdef,
            [0x02, 0x12, 0x34, 0xb7, 0x2f, 0x2d],
        ),
        (
            0x8056c2e21c000052,
            0x0000000001,
            [0x32, 0x00, 0x00, 0x1c, 0xe2, 0xc3],
        ),
        (
            0xffffffffffffffff,
            0x1234567890,
            [0xfe, 0xed, 0xcb, 0xa9, 0x87, 0x6f],
        ),
        (0x0, 0x0102030405, [0x02, 0x01, 0x02, 0x03, 0x04, 0x05]),
        (
            0xa8a2c3c10c1a68de,
            0xb65799c8f6,
            [0xde, 0xde, 0x4d, 0x95, 0x09, 0x35],
        ),
    ];

    #[test]
    fn known_vectors_round_trip_in_both_directions() {
        for (nwid, node, mac) in VECTORS {
            assert_eq!(mac_of(node, nwid), mac, "{nwid:x} {node:x}");
            assert_eq!(node_of(mac, nwid), Some(node));
        }
    }

    #[test]
    fn the_reserved_prefix_octet_is_replaced() {
        for low in [0x50, 0x52, 0x53] {
            assert_eq!(first_octet(low), 0x32, "{low:#x}");
        }
        assert_eq!(first_octet(0x4e), 0x4e);
        assert_eq!(first_octet(0x01), 0x02);
    }

    #[test]
    fn foreign_octets_zero_and_reserved_nodes_are_rejected() {
        let nwid = 0x8056c2e21c000001;
        let mut mac = mac_of(0x1234abcdef, nwid);
        mac[0] ^= 0x04;
        assert_eq!(node_of(mac, nwid), None);
        assert_eq!(node_of([0x02, 0x00, 0x00, 0x00, 0x00, 0x00], 0), None);
        assert_eq!(node_of([0xff; 6], nwid), None);
        assert_eq!(node_of(mac_of(0, nwid), nwid), None);
    }

    #[test]
    fn exhaustive_low_bytes_never_panic_and_round_trip() {
        for nwid in [0u64, 1, 0x52, u64::MAX, 0x8056c2e21c000001] {
            for byte in 0..=255u64 {
                let node = 0x0001_0000_0000 | byte | (byte << 16);
                assert_eq!(node_of(mac_of(node, nwid), nwid), Some(node));
            }
        }
    }

    #[test]
    fn text_forms_are_fixed_width_lowercase() {
        assert_eq!(node_text(0xab), "00000000ab");
        assert_eq!(network("8056C2E21C000001"), Some(0x8056c2e21c000001));
        assert_eq!(network("8056c2e21c00000"), None);
    }
}
