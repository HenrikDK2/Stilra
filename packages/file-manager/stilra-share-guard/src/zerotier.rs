//! ZeroTier derives each member's Ethernet address from its node ID and the
//! network ID, and drops frames whose source address does not match the
//! sending node. A neighbour entry on a ZeroTier interface therefore names
//! the peer's node, whatever virtual IP it uses.

fn first_octet(network: u64) -> u64 {
    let octet = (network & 0xfe) | 0x02;
    // ZeroTier skips 0x52, which KVM uses.
    if octet == 0x52 { 0x32 } else { octet }
}

fn mask(network: u64) -> u64 {
    (((network >> 8) & 0xff) << 32)
        | (((network >> 16) & 0xff) << 24)
        | (((network >> 24) & 0xff) << 16)
        | (((network >> 32) & 0xff) << 8)
        | ((network >> 40) & 0xff)
}

fn to_int(mac: [u8; 6]) -> u64 {
    mac.iter().fold(0, |acc, b| (acc << 8) | u64::from(*b))
}

/// The address ZeroTier gives `node` on `network`.
pub fn mac(node: u64, network: u64) -> [u8; 6] {
    let value = (first_octet(network) << 40) | ((node & 0xff_ffff_ffff) ^ mask(network));
    let bytes = value.to_be_bytes();
    [bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]]
}

/// The node behind `mac` on `network`, if the address has ZeroTier's form.
pub fn node(mac_address: [u8; 6], network: u64) -> Option<u64> {
    let value = to_int(mac_address);
    if value >> 40 != first_octet(network) {
        return None;
    }
    let node = (value & 0xff_ffff_ffff) ^ mask(network);
    // Node IDs never start with 0xff and are never zero (reserved).
    (node >> 32 != 0xff && node != 0 && mac(node, network) == mac_address).then_some(node)
}

#[cfg(test)]
mod tests {
    use super::*;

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
