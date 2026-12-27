//! IDs as ZeroTier writes them. A neighbor-cache MAC names its device through
//! `stilra_network_api::zerotier`: reading the table needs no token and proves the
//! device is on that network.

pub(super) fn network(id: &str) -> Option<u64> {
    super::valid_id(id).then(|| u64::from_str_radix(id, 16).ok())?
}

pub(super) fn node_text(node: u64) -> String {
    format!("{node:010x}")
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
