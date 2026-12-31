//! ZeroTier derives each member's Ethernet address from its node ID and the
//! network ID (`MAC::fromAddress` upstream), and drops frames whose source
//! address does not match the sending node. A neighbor entry on a ZeroTier
//! interface therefore names the peer's node, whatever virtual IP it uses.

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

/// The address ZeroTier gives `node` on `network`.
///
/// ```
/// use stilra_network_api::zerotier;
/// let address = zerotier::mac(0x1234abcdef, 0x8056c2e21c000001);
/// assert_eq!(address, [0x02, 0x12, 0x34, 0xb7, 0x2f, 0x2d]);
/// assert_eq!(zerotier::node(address, 0x8056c2e21c000001), Some(0x1234abcdef));
/// ```
pub fn mac(node: u64, network: u64) -> [u8; 6] {
    let low = (node & 0xff_ffff_ffff) ^ mask(network);
    let [_, _, address @ ..] = (u64::from(first_octet(network)) << 40 | low).to_be_bytes();

    address
}

/// The node behind `mac` on `network`. None unless the first octet matches this
/// network: devices bridged behind a member and other neighbors fail that check.
pub fn node(mac: [u8; 6], network: u64) -> Option<u64> {
    if mac[0] != first_octet(network) {
        return None;
    }

    let mut low = [0; 8];
    low[3..].copy_from_slice(&mac[1..]);
    let node = u64::from_be_bytes(low) ^ mask(network);
    // A member's address is never zero or in the reserved 0xff range.
    (node != 0 && node >> 32 != 0xff).then_some(node)
}

/// Whether `id` is a 16-digit hexadecimal ZeroTier network ID.
#[inline]
pub fn valid_network_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `id` is a 10-digit hexadecimal ZeroTier node ID.
#[inline]
pub fn valid_node_id(id: &str) -> bool {
    id.len() == 10 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parse a 16-digit hexadecimal ZeroTier network ID.
#[inline]
pub fn parse_network_id(id: &str) -> Option<u64> {
    valid_network_id(id)
        .then(|| u64::from_str_radix(id, 16).ok())
        .flatten()
}

/// Parse a 10-digit hexadecimal ZeroTier node ID.
#[inline]
pub fn parse_node_id(id: &str) -> Option<u64> {
    valid_node_id(id)
        .then(|| u64::from_str_radix(id, 16).ok())
        .flatten()
}

/// Format a 40-bit ZeroTier node ID as 10 lowercase hex digits into a stack buffer.
#[inline]
pub fn format_node_id(node: u64, buf: &mut [u8; 10]) -> &str {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for (i, slot) in buf.iter_mut().enumerate() {
        let shift = (9 - i) * 4;
        *slot = HEX[((node >> shift) & 0xf) as usize];
    }
    // Every byte is an ASCII hex digit from `HEX`, so UTF-8 conversion is infallible.
    std::str::from_utf8(buf).unwrap_or("")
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
        for (nwid, node, address) in VECTORS {
            assert_eq!(mac(node, nwid), address, "{nwid:x} {node:x}");
            assert_eq!(super::node(address, nwid), Some(node));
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
        let mut address = mac(0x1234abcdef, nwid);
        address[0] ^= 0x04;
        assert_eq!(super::node(address, nwid), None);
        assert_eq!(super::node([0x02, 0x00, 0x00, 0x00, 0x00, 0x00], 0), None);
        assert_eq!(super::node([0xff; 6], nwid), None);
        assert_eq!(super::node(mac(0, nwid), nwid), None);
        assert_eq!(super::node(mac(0xff_0000_0001, nwid), nwid), None);
        assert_eq!(
            super::node(mac(0xfe_0000_0001, nwid), nwid),
            Some(0xfe_0000_0001)
        );
    }

    #[test]
    fn exhaustive_low_bytes_never_panic_and_round_trip() {
        for nwid in [0u64, 1, 0x52, u64::MAX, 0x8056c2e21c000001] {
            for byte in 0..=255u64 {
                let node = 0x0001_0000_0000 | byte | (byte << 16);
                assert_eq!(super::node(mac(node, nwid), nwid), Some(node));
            }
        }
    }

    #[test]
    fn node_and_address_round_trip_on_each_network() {
        let network = 0x8056_c2e2_1c00_0001;
        let node_id = 0x89_e92c_eee5;
        let address = mac(node_id, network);
        assert_eq!(address[0], 0x02 | (network as u8 & 0xfe));
        assert_eq!(super::node(address, network), Some(node_id));
        // The same node has another address on another network.
        let other = 0x1c33_c1ce_b000_0002;
        assert_ne!(mac(node_id, other), address);
        assert_ne!(super::node(address, other), Some(node_id));
        // KVM's prefix is skipped.
        assert_eq!(mac(node_id, 0x52)[0], 0x32);
        assert_eq!(super::node([0x02, 0, 0, 0, 0, 0], 0), None);
    }
}
