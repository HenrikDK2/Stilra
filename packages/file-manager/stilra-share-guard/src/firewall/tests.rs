use super::*;
use crate::pairs::Prefix;

fn pair(interface: &str, ip: &str, length: u8) -> Pair {
    Pair {
        interface: interface.into(),
        prefix: Prefix::new(ip.parse().unwrap(), length).unwrap(),
    }
}

fn drops() -> Vec<Drop> {
    vec![
        Drop {
            device: Device::Ip("192.0.2.9".parse().unwrap()),
            secs: None,
        },
        Drop {
            device: Device::Ip("fd00::9".parse().unwrap()),
            secs: Some(3600),
        },
        Drop {
            device: Device::Mac([2, 0, 0, 0, 0, 9]),
            secs: None,
        },
        Drop {
            device: Device::ZeroTier(0x89_e92c_eee5),
            secs: None,
        },
    ]
}

#[test]
fn nftables_updates_bans_before_allows_in_one_transaction() {
    let allow = [
        pair("wlan0", "192.168.1.0", 24),
        pair("wlan0", "fd00:1::", 64),
    ]
    .into();
    let network = 0x8056_c2e2_1c00_0001;
    let text = script(Backend::Nftables, &drops(), &[network], &allow);
    let zt = format_mac(&zerotier::mac(0x89_e92c_eee5, network));
    assert_eq!(
        text,
        format!(
            "flush set inet nixos-fw stilra-ban4\n\
             add element inet nixos-fw stilra-ban4 {{ 192.0.2.9 }}\n\
             flush set inet nixos-fw stilra-ban6\n\
             add element inet nixos-fw stilra-ban6 {{ fd00::9 timeout 3600s }}\n\
             flush set inet nixos-fw stilra-banmac\n\
             add element inet nixos-fw stilra-banmac {{ 02:00:00:00:00:09, {zt} }}\n\
             flush set inet nixos-fw stilra-allow4\n\
             add element inet nixos-fw stilra-allow4 {{ \"wlan0\" . 192.168.1.0/24 }}\n\
             flush set inet nixos-fw stilra-allow6\n\
             add element inet nixos-fw stilra-allow6 {{ \"wlan0\" . fd00:1::/64 }}\n"
        )
    );
}

#[test]
fn nothing_shared_means_every_set_is_emptied() {
    let text = script(Backend::Nftables, &[], &[], &BTreeSet::new());
    assert!(!text.contains("add element"));
    assert_eq!(text.matches("flush set").count(), 5);
}

#[test]
fn ipset_stages_each_set_and_swaps_it_in() {
    let allow = [pair("ztabc", "10.147.17.0", 24)].into();
    let text = script(Backend::Iptables, &drops(), &[], &allow);
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(
        lines[0],
        "create stilra-ban4-next hash:ip family inet timeout 0 -exist"
    );
    assert!(lines.contains(&"add stilra-ban4-next 192.0.2.9 timeout 0"));
    assert!(lines.contains(&"add stilra-ban6-next fd00::9 timeout 3600"));
    assert!(lines.contains(&"add stilra-allow4-next 10.147.17.0/24,ztabc"));
    let ban = text.find("swap stilra-ban4-next").unwrap();
    let allow = text.find("swap stilra-allow4-next").unwrap();
    assert!(ban < allow);
    // Without a joined network a ZeroTier ban has no address to drop yet.
    assert!(!text.contains("89:e9"));
}
