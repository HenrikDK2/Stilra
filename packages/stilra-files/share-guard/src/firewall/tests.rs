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
fn nftables_updates_bans_before_allows() {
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
    assert!(lines.contains(&"add stilra-ban4-next 192.0.2.9 timeout 0 -exist"));
    assert!(lines.contains(&"add stilra-ban6-next fd00::9 timeout 3600 -exist"));
    assert!(lines.contains(&"add stilra-allow4-next 10.147.17.0/24,ztabc -exist"));
    let ban = text.find("swap stilra-ban4-next").unwrap();
    let allow = text.find("swap stilra-allow4-next").unwrap();
    assert!(ban < allow);
    // Without a joined network a ZeroTier ban has no address to drop yet.
    assert!(!text.contains("89:e9"));
}

#[test]
fn duplicate_drop_targets_keep_permanent_ban_and_longer_timeout() {
    let ip4: IpAddr = "192.0.2.9".parse().unwrap();
    let ip4_rev: IpAddr = "192.0.2.10".parse().unwrap();
    let ip6: IpAddr = "fd00::9".parse().unwrap();
    let network = 0x8056_c2e2_1c00_0001;
    let zt_node = 0x89_e92c_eee5;
    let zt_mac = zerotier::mac(zt_node, network);
    let zt_mac_str = format_mac(&zt_mac);
    let drops = vec![
        // Permanent first, then 10m block (must stay permanent, never downgrade).
        Drop {
            device: Device::Ip(ip4),
            secs: None,
        },
        Drop {
            device: Device::Ip(ip4),
            secs: Some(600),
        },
        // 10m block first, then permanent (permanent must still win).
        Drop {
            device: Device::Ip(ip4_rev),
            secs: Some(600),
        },
        Drop {
            device: Device::Ip(ip4_rev),
            secs: None,
        },
        // Two temporary blocks: longer timeout wins.
        Drop {
            device: Device::Ip(ip6),
            secs: Some(300),
        },
        Drop {
            device: Device::Ip(ip6),
            secs: Some(900),
        },
        // ZeroTier permanent ban colliding with temporary MAC block & duplicate network ID.
        Drop {
            device: Device::ZeroTier(zt_node),
            secs: None,
        },
        Drop {
            device: Device::Mac(zt_mac),
            secs: Some(600),
        },
        // Zero-second timeout must never be emitted (ipset treats timeout 0 as permanent).
        Drop {
            device: Device::Ip("192.0.2.11".parse().unwrap()),
            secs: Some(0),
        },
    ];

    let [nft_bans, _] = scripts(
        Backend::Nftables,
        &drops,
        &[network, network],
        &BTreeSet::new(),
    );
    assert_eq!(nft_bans.matches("192.0.2.9").count(), 1);
    assert_eq!(nft_bans.matches("192.0.2.10").count(), 1);
    assert!(!nft_bans.contains("192.0.2.9 timeout"));
    assert!(!nft_bans.contains("192.0.2.10 timeout"));
    assert!(!nft_bans.contains("192.0.2.11"));
    assert!(nft_bans.contains("fd00::9 timeout 900s"));
    assert!(!nft_bans.contains("timeout 300s"));
    assert_eq!(nft_bans.matches(&zt_mac_str).count(), 1);
    assert!(!nft_bans.contains(&format!("{zt_mac_str} timeout")));

    let [ipset_bans, _] = scripts(
        Backend::Iptables,
        &drops,
        &[network, network],
        &BTreeSet::new(),
    );
    let add_lines: Vec<_> = ipset_bans
        .lines()
        .filter(|l| l.starts_with("add "))
        .collect();
    assert!(add_lines.iter().all(|l| l.ends_with(" -exist")));
    assert_eq!(ipset_bans.matches("192.0.2.9").count(), 1);
    assert!(ipset_bans.contains("add stilra-ban4-next 192.0.2.9 timeout 0 -exist"));
    assert_eq!(ipset_bans.matches("192.0.2.10").count(), 1);
    assert!(ipset_bans.contains("add stilra-ban4-next 192.0.2.10 timeout 0 -exist"));
    assert!(!ipset_bans.contains("192.0.2.11"));
    assert!(ipset_bans.contains("add stilra-ban6-next fd00::9 timeout 900 -exist"));
    assert_eq!(ipset_bans.matches(&zt_mac_str).count(), 1);
    assert!(ipset_bans.contains(&format!(
        "add stilra-banmac-next {zt_mac_str} timeout 0 -exist"
    )));

    if let Some(result) = loads(&[nft_bans]) {
        assert_eq!(result, [true]);
    }
}

fn overlapping() -> BTreeSet<Pair> {
    [
        pair("wlan0", "192.168.1.0", 24),
        pair("wlan0", "192.168.1.5", 32),
        pair("wlan0", "fd00:1::", 64),
        pair("wlan0", "fd00:1::5", 128),
        pair("wlan0", "fd00:1::", 56),
        pair("eth0", "192.168.1.5", 32),
    ]
    .into()
}

#[test]
fn prefixes_another_prefix_of_the_interface_covers_are_dropped() {
    let allow = overlapping();
    let kept: Vec<_> = collapse(&allow)
        .iter()
        .map(|p| format!("{}:{}/{}", p.interface, p.prefix.address, p.prefix.length))
        .collect();
    assert_eq!(
        kept,
        [
            "eth0:192.168.1.5/32",
            "wlan0:192.168.1.0/24",
            "wlan0:fd00:1::/56"
        ]
    );
}

#[test]
fn bans_and_allows_are_separate_transactions() {
    let [bans, allows] = scripts(Backend::Nftables, &drops(), &[], &overlapping());
    assert!(bans.contains("stilra-ban4") && !bans.contains("allow"));
    assert!(allows.contains("stilra-allow4") && !allows.contains("ban"));
    assert_eq!(allows.matches("flush set").count(), 2);
    assert_eq!(
        close_allows(Backend::Nftables)
            .matches("add element")
            .count(),
        0
    );
}

const SETS: &str = "table inet nixos-fw {\n\
    set stilra-allow4 { type ifname . ipv4_addr; flags interval; }\n\
    set stilra-allow6 { type ifname . ipv6_addr; flags interval; }\n\
    set stilra-ban4 { type ipv4_addr; flags timeout; }\n\
    set stilra-ban6 { type ipv6_addr; flags timeout; }\n\
    set stilra-banmac { type ether_addr; flags timeout; }\n}\n";

/// Load `scripts` into a fresh network namespace after the module's set
/// declarations; `None` without nft and user namespaces here.
fn loads(scripts: &[String]) -> Option<Vec<bool>> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("stilra-fw-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let mut files = vec![SETS.to_owned()];
    files.extend(scripts.iter().cloned());
    let mut paths = Vec::new();
    for (index, text) in files.iter().enumerate() {
        let path = dir.join(format!("{index}.nft"));
        std::fs::write(&path, text).ok()?;
        paths.push(path);
    }
    let shell = r#"nft -f "$0" || exit 99; for f in "$@"; do nft -f "$f" >/dev/null 2>&1; printf '%s' "$?"; done"#;
    let out = std::process::Command::new("unshare")
        .args(["-rn", "sh", "-c", shell])
        .args(&paths)
        .output()
        .ok()?;
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.code() != Some(99) && text.len() == scripts.len())
        .then(|| text.chars().map(|c| c == '0').collect())
}

#[test]
fn the_generated_script_loads_into_nft_even_with_overlapping_prefixes() {
    let raw: BTreeSet<Pair> = overlapping();
    let [bans, allows] = scripts(Backend::Nftables, &drops(), &[], &raw);
    // What the kernel does with the uncollapsed elements.
    let naive = "flush set inet nixos-fw stilra-allow4\n\
        add element inet nixos-fw stilra-allow4 { \"wlan0\" . 192.168.1.0/24, \"wlan0\" . 192.168.1.5/32 }\n";
    let Some(result) = loads(&[bans, allows, naive.into()]) else {
        assert!(
            std::env::var_os("STILRA_REQUIRE_NFT").is_none(),
            "nft needs namespaces"
        );
        return;
    };
    assert_eq!(result, [true, true, false]);
}

fn probe_iptables_rule(rule: &str) -> bool {
    let script = format!(
        "printf '*filter\n:t - [0:0]\n{rule}\nCOMMIT\n' | iptables-restore >/dev/null 2>&1"
    );
    std::process::Command::new("unshare")
        .args(["-rn", "sh", "-c", &script])
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn share_guard_nix_iptables_reload_is_atomic_without_fail_open_window() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../nix/modules/share-guard.nix");
    let nix = std::fs::read_to_string(&path).expect("read nix/modules/share-guard.nix");
    let start = nix
        .find("iptablesCommands = ''")
        .expect("iptablesCommands block");
    let body = &nix[start..];
    let end = body.find("\n  '';").expect("end of iptablesCommands");
    let block = &body[..end];

    // Must apply rules atomically via iptables-restore / ip6tables-restore --noflush
    // with jump deletion and insertion in the same COMMIT transaction.
    assert!(block.contains("iptables-restore"));
    assert!(block.contains("ip6tables-restore"));
    assert!(block.contains("$restore -w --noflush"));
    assert!(block.contains(":stilra-share - [0:0]"));
    assert!(block.contains("''${deletes}-I INPUT 1 -p tcp --dport 445 -j stilra-share"));
    assert!(block.contains("COMMIT"));
    assert!(!block.contains("-F stilra-share"));
    assert!(!block.contains("-D INPUT \"$idx\""));
    assert!(!block.contains("2>/dev/null || true"));

    // Simulate Nix indented-string evaluation: strip 4-space common indent,
    // unescape `''$` -> `$`, and stub `${ipset}` to `true`.
    let shell_body: String = block
        .lines()
        .skip(1)
        .map(|l| l.strip_prefix("    ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("''$", "$")
        .replace("${ipset}", "true");
    let syntax = std::process::Command::new("sh")
        .args(["-n", "-c", &shell_body])
        .output()
        .expect("run sh -n");
    assert!(
        syntax.status.success(),
        "shell syntax error: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let probe = std::process::Command::new("unshare")
        .args([
            "-rn",
            "sh",
            "-c",
            "command -v iptables-restore >/dev/null && command -v ip6tables-restore >/dev/null",
        ])
        .status();
    if !matches!(probe, Ok(s) if s.success()) {
        assert!(
            std::env::var_os("STILRA_REQUIRE_NFT").is_none(),
            "iptables-restore needs namespaces"
        );
        return;
    }

    let has_ipset = std::process::Command::new("sh")
        .args(["-c", "command -v ipset >/dev/null"])
        .status()
        .is_ok_and(|s| s.success());
    let has_hashlimit = probe_iptables_rule(
        "-A t -m hashlimit --hashlimit-above 30/min --hashlimit-burst 30 --hashlimit-mode srcip --hashlimit-name probe -j DROP",
    );
    let has_limit_log = probe_iptables_rule(
        "-A t -m limit --limit 10/min --limit-burst 5 -j LOG --log-prefix \"p: \" --log-level 6",
    );
    let runnable = shell_body
        .lines()
        .filter(|l| has_ipset || !l.contains("-m set --match-set"))
        .filter(|l| has_hashlimit || !l.contains("-m hashlimit"))
        .filter(|l| has_limit_log || !l.contains("-j LOG"))
        .collect::<Vec<_>>()
        .join("\n");
    let harness = format!(
        "set -e\n\
         iptables -w -A INPUT -i lo -j ACCEPT\n\
         ip6tables -w -A INPUT -i lo -j ACCEPT\n\
         {runnable}\n\
         {runnable}\n\
         iptables -w -S INPUT\n\
         ip6tables -w -S INPUT\n"
    );
    let out = std::process::Command::new("unshare")
        .args(["-rn", "sh", "-c", &harness])
        .output()
        .expect("run extracted iptablesCommands in netns");
    assert!(
        out.status.success(),
        "extracted iptablesCommands failed in netns: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout
            .lines()
            .filter(|l| *l == "-A INPUT -p tcp -m tcp --dport 445 -j stilra-share")
            .count(),
        2
    );
}
