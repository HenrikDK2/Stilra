#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::fs::MetadataExt;
use stilra_os::file_tree::Stage;
use stilra_samba_admin::devices::{Bans, Entry, Reason};

#[test]
fn record_blocks_skips_banned_and_preserves_distinct_causes() {
    let ip: IpAddr = "192.0.2.50".parse().unwrap();
    let ip_dev = Device::Ip(ip);
    let attacker = Device::Mac([2, 0, 0, 0, 0, 1]);
    let legit = Device::Mac([2, 0, 0, 0, 0, 2]);
    let banned_mac = Device::Mac([2, 0, 0, 0, 0, 9]);
    let bans = Bans {
        banned: vec![Entry {
            key: banned_mac.to_string(),
            reason: Reason::Source,
            at: 100,
            owner: None,
        }],
        strikes: Vec::new(),
    };
    let mut blocks = Vec::new();

    // Already-banned device must not be added to temporary blocks.
    record_blocks(
        &mut blocks,
        &bans,
        Source {
            device: banned_mac,
            ip,
        },
        &[banned_mac],
        1_600,
    );
    assert!(blocks.is_empty());

    // Block IP for attacker, then again for attacker (merges to max until),
    // then for a distinct legit cause (must NOT overwrite attacker's cause).
    record_blocks(
        &mut blocks,
        &bans,
        Source {
            device: attacker,
            ip,
        },
        &[ip_dev],
        1_300,
    );
    record_blocks(
        &mut blocks,
        &bans,
        Source {
            device: attacker,
            ip,
        },
        &[ip_dev],
        1_600,
    );
    record_blocks(
        &mut blocks,
        &bans,
        Source { device: legit, ip },
        &[ip_dev],
        1_900,
    );
    assert_eq!(
        blocks,
        vec![(ip_dev, 1_600, attacker), (ip_dev, 1_900, legit)]
    );

    // Releasing `legit` (as reload() does) must leave `attacker`'s block active.
    blocks.retain(|(_, _, cause)| *cause != legit);
    assert_eq!(blocks, vec![(ip_dev, 1_600, attacker)]);
}

#[test]
fn prune_devices_removes_newly_banned_blocks() {
    let mac = Device::Mac([2, 0, 0, 0, 0, 9]);
    let ip = Device::Ip("192.0.2.50".parse().unwrap());
    let mut blocks = vec![(mac, 1_600, mac), (ip, 1_600, mac)];

    prune_devices(&mut blocks, &[mac]);
    assert_eq!(blocks, vec![(ip, 1_600, mac)]);
}

#[test]
fn notices_are_capped_and_never_handed_over_by_path() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".notices-").unwrap();
    let uid = stilra_sys::peercred::effective_uid();
    let notice = Notice::lockout("Anna", "Photos");
    for serial in 0..notice::MAX_WAITING as u64 {
        assert!(leave(stage.path(), uid, serial, &notice).unwrap());
    }
    assert!(!leave(stage.path(), uid, 99, &notice).unwrap());
    let directory = stage.path().join(uid.to_string());
    let meta = fs::metadata(&directory).unwrap();
    assert_eq!((meta.uid(), meta.mode() & 0o777), (uid, 0o700));
    assert_eq!(
        fs::read_dir(&directory).unwrap().count(),
        notice::MAX_WAITING
    );
}

#[test]
fn a_planted_symlink_neither_loses_the_notice_nor_lends_its_permissions() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".notices-").unwrap();
    let uid = stilra_sys::peercred::effective_uid();
    let directory = stage.path().join(uid.to_string());
    let target = stage.path().join("target");
    fs::write(&target, "mine").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o777)).unwrap();
    fs::create_dir_all(&directory).unwrap();
    let now = stilra_samba_admin::devices::now();
    for at in now.saturating_sub(2)..now + 3 {
        std::os::unix::fs::symlink(&target, directory.join(format!("{at}-1.json"))).unwrap();
    }
    let notice = Notice::lockout("Anna", "Photos");
    assert!(leave(stage.path(), uid, 1, &notice).unwrap());
    assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
    assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o777);
    let made: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .filter(|e| !e.file_type().unwrap().is_symlink())
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].metadata().unwrap().mode() & 0o777, 0o644);
}

fn source_audit_batch(peer: IpAddr) -> Vec<u8> {
    use stilra_share_guard::limits::SOURCE_FAILURES;
    let mut batch = String::new();
    for index in 0..SOURCE_FAILURES {
        let message = stilra_json::obj! {
            "timestamp" => "2000-01-01T00:00:00Z",
            "type" => "Authentication",
            "Authentication" => stilra_json::obj! {
                "clientAccount" => format!("fixture-{index}"),
                "status" => "NT_STATUS_NO_SUCH_USER",
                "remoteAddress" => format!("ipv4:{peer}:445"),
            },
        };
        let raw = stilra_json::dumps(&message, stilra_json::Style::Compact);
        let audit = stilra_json::obj! { "_SYSTEMD_UNIT" => "samba-smbd.service", "MESSAGE" => raw };
        batch.push_str(&stilra_json::dumps(&audit, stilra_json::Style::Compact));
        batch.push('\n');
    }
    batch.into_bytes()
}

#[test]
fn complete_audits_before_eof_produce_a_block_and_a_reloadable_strike() {
    use super::super::{PendingLines, state};
    use stilra_share_guard::{
        defense::Defense,
        firewall::{self, Backend},
        limits::{SOURCE_BLOCK_SECS, SOURCE_FAILURES},
        runtime::Allowed,
    };

    let ip = "192.0.2.9".parse().unwrap();
    let neighbour = check::Neighbour {
        interface: "fixture0".into(),
        mac: [2, 0, 0, 0, 0, 9],
    };
    let device = check::device(&neighbour, &Allowed::default()).unwrap();
    let source = Source { device, ip };
    let now = 1_000;

    let mut defense = Defense::default();
    let mut blocks = Vec::new();
    let batch = source_audit_batch(ip);
    let mut stream = batch.as_slice();
    let mut lines = PendingLines::default();
    let batch = lines.read(&mut stream).unwrap();
    assert!(batch.closed);
    assert_eq!(batch.lines.len(), SOURCE_FAILURES);
    for (index, line) in batch.lines.iter().enumerate() {
        let event = audit::event(line).unwrap();
        assert_eq!(event.ip(), ip);
        assert!(event.failed());
        let actions = defense.failure(now, source, None);
        if index + 1 < SOURCE_FAILURES {
            assert!(actions.is_empty());
            continue;
        }

        let [Action::Block { devices, secs }, Action::Save] = actions.as_slice() else {
            panic!("expected a block and a saved strike");
        };

        assert_eq!(*secs, SOURCE_BLOCK_SECS);
        record_blocks(&mut blocks, &defense.bans, source, devices, now + secs);
    }

    let mut snapshot = None;
    defense
        .persist(Bans::default(), |bans| {
            snapshot = bans.encode();
            Ok(())
        })
        .unwrap();
    let saved = Bans::decode(snapshot.unwrap().as_bytes()).unwrap();
    assert_eq!(saved.strikes.len(), 1);
    assert_eq!(saved.strikes[0].key, device.to_string());
    state::merge_reload_bans(&mut defense, &mut blocks, saved);
    let drops = state::collect_drops(&defense.bans.banned, &mut blocks, now);
    let scripts = firewall::scripts(Backend::Nftables, &drops, &[], &Default::default());
    let bans = &scripts[0];
    assert!(bans.contains(&format!(
        "stilra-ban4 {{ {ip} timeout {SOURCE_BLOCK_SECS}s }}"
    )));
    assert!(bans.contains(&format!(
        "stilra-banmac {{ 02:00:00:00:00:09 timeout {SOURCE_BLOCK_SECS}s }}"
    )));
}

#[test]
fn reboot_reloads_permanent_lan_mac_ban_without_banning_leased_ipv4() {
    use super::super::{PendingLines, state};
    use stilra_share_guard::{
        defense::Defense,
        firewall::{self, Backend, Drop},
        limits::{SOURCE_BLOCK_SECS, SOURCE_FAILURES, SOURCE_WINDOW_SECS},
        runtime::Allowed,
    };

    let ip: IpAddr = "192.0.2.3".parse().unwrap();
    let neighbour = check::Neighbour {
        interface: "fixture0".into(),
        mac: [2, 0, 0, 0, 0, 3],
    };
    let device = check::device(&neighbour, &Allowed::default()).unwrap();
    let source = Source { device, ip };
    let mut defense = Defense::default();
    let mut blocks = Vec::new();
    let first_wave = 1_000;
    let second_wave = first_wave + SOURCE_WINDOW_SECS + 60;

    for (wave, at) in [first_wave, second_wave].into_iter().enumerate() {
        let raw = source_audit_batch(ip);
        let mut stream = raw.as_slice();
        let batch = PendingLines::default().read(&mut stream).unwrap();
        assert_eq!(batch.lines.len(), SOURCE_FAILURES);
        let mut last = Vec::new();
        for line in &batch.lines {
            let event = audit::event(line).unwrap();
            assert_eq!(event.ip(), ip);
            assert!(event.failed());
            last = defense.failure(at, source, None);
        }

        if wave == 0 {
            let [Action::Block { devices, secs }, Action::Save] = last.as_slice() else {
                panic!("expected first wave temporary block: {last:?}");
            };

            record_blocks(&mut blocks, &defense.bans, source, devices, at + secs);
        } else {
            let [
                Action::Ban {
                    devices: banned,
                    reason: Reason::Source,
                },
                Action::Block {
                    devices: leased,
                    secs,
                },
                Action::Save,
            ] = last.as_slice()
            else {
                panic!("expected second wave permanent MAC ban + leased IP block: {last:?}");
            };

            assert_eq!(banned, &[device]);
            assert_eq!(leased, &[Device::Ip(ip)]);
            assert_eq!(*secs, SOURCE_BLOCK_SECS);
            prune_devices(&mut blocks, banned);
            record_blocks(&mut blocks, &defense.bans, source, leased, at + secs);
        }
    }

    let mut snapshot = None;
    defense
        .persist(Bans::default(), |bans| {
            snapshot = bans.encode();
            Ok(())
        })
        .unwrap();
    let saved = Bans::decode(snapshot.unwrap().as_bytes()).unwrap();
    assert!(saved.is_banned(&device));
    assert!(!saved.is_banned(&Device::Ip(ip)));

    let rebooted = Defense::new(saved);
    let mut rebooted_blocks = Vec::new();
    let drops = state::collect_drops(
        &rebooted.bans.banned,
        &mut rebooted_blocks,
        second_wave + 10,
    );
    assert_eq!(drops, vec![Drop { device, secs: None }]);
    let scripts = firewall::scripts(Backend::Nftables, &drops, &[], &Default::default());
    let bans = &scripts[0];
    assert!(bans.contains("add element inet nixos-fw stilra-banmac { 02:00:00:00:00:03 }\n"));
    assert!(!bans.contains("timeout"));
    assert!(!bans.contains(&ip.to_string()));
    assert!(!bans.contains("add element inet nixos-fw stilra-ban4"));
}
