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
