//! IDs as ZeroTier writes them. A neighbor-cache MAC names its device through
//! `stilra_network_api::zerotier`: reading the table needs no token and proves the
//! device is on that network.

#[inline]
pub fn network(id: &str) -> Option<u64> {
    stilra_network_api::zerotier::parse_network_id(id)
}

#[inline]
pub fn format_node(node: u64, buf: &mut [u8; 10]) -> &str {
    stilra_network_api::zerotier::format_node_id(node, buf)
}

#[inline]
pub fn node_text(node: u64) -> String {
    let mut buf = [0u8; 10];
    format_node(node, &mut buf).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_forms_are_fixed_width_lowercase() {
        assert_eq!(node_text(0xab), "00000000ab");
        assert_eq!(network("8056C2E21C000001"), Some(0x8056c2e21c000001));
        assert_eq!(network("8056c2e21c00000"), None);
    }
}
