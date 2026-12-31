#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_samba_admin::devices::{Bans, Entry, Reason};

#[test]
fn collect_drops_prunes_banned_and_expired_blocks_and_deduplicates() {
    let mac = Device::Mac([2, 0, 0, 0, 0, 9]);
    let ip_banned = Device::Ip("192.0.2.9".parse().unwrap());
    let ip_temp = Device::Ip("192.0.2.20".parse().unwrap());
    let ip_expired = Device::Ip("192.0.2.30".parse().unwrap());

    let banned = vec![
        Entry {
            key: mac.to_string(),
            reason: Reason::Source,
            at: 100,
            owner: None,
        },
        Entry {
            key: ip_banned.to_string(),
            reason: Reason::Source,
            at: 100,
            owner: None,
        },
    ];
    let now = 1_000;
    let mut blocks = vec![
        (mac, now + 600, mac),
        (ip_expired, now, ip_expired),
        (ip_temp, now + 300, ip_temp),
        (ip_temp, now + 900, ip_temp),
    ];

    let drops = collect_drops(&banned, &mut blocks, now);

    // Banned and expired blocks must be pruned from state.
    assert!(blocks.iter().all(|(d, _, _)| *d == ip_temp));
    // Permanent bans stay permanent and temporary duplicates keep the max timeout.
    assert_eq!(
        drops,
        vec![
            Drop {
                device: mac,
                secs: None,
            },
            Drop {
                device: ip_banned,
                secs: None,
            },
            Drop {
                device: ip_temp,
                secs: Some(900),
            },
        ]
    );
}

#[test]
fn merge_reload_bans_prunes_newly_banned_devices_from_blocks() {
    let mac = Device::Mac([2, 0, 0, 0, 0, 9]);
    let other = Device::Ip("192.0.2.44".parse().unwrap());
    let mut defense = Defense::new(Bans::default());
    let mut blocks = vec![(mac, 2_000, mac), (other, 2_000, other)];

    let reloaded = Bans {
        banned: vec![Entry {
            key: mac.to_string(),
            reason: Reason::Source,
            at: 1_500,
            owner: None,
        }],
        strikes: Vec::new(),
    };
    merge_reload_bans(&mut defense, &mut blocks, reloaded);

    assert!(defense.bans.is_banned(&mac));
    assert_eq!(blocks, vec![(other, 2_000, other)]);
}
