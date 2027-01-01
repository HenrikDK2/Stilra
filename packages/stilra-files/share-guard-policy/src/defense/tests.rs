#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn lan(last: u8) -> Source {
    Source {
        device: Device::Mac([2, 0, 0, 0, 0, last]),
        ip: format!("192.168.1.{last}").parse().unwrap(),
    }
}

fn node(id: u64) -> Source {
    Source {
        device: Device::ZeroTier(id),
        ip: "10.147.17.5".parse().unwrap(),
    }
}

#[test]
fn a_source_is_blocked_then_banned_on_the_second_block_within_a_day() {
    let mut defense = Defense::default();
    let source = lan(9);
    for i in 0..SOURCE_FAILURES as u64 - 1 {
        assert!(defense.failure(i, source, None).is_empty());
    }
    let actions = defense.failure(20, source, None);
    assert_eq!(
        actions[0],
        Action::Block {
            devices: vec![source.device, Device::Ip(source.ip)],
            secs: SOURCE_BLOCK_SECS
        }
    );
    // Failures older than the window do not count.
    for i in 0..SOURCE_FAILURES as u64 - 1 {
        assert!(defense.failure(100 + i, source, None).is_empty());
    }
    assert!(
        defense
            .failure(100 + SOURCE_WINDOW_SECS, source, None)
            .is_empty()
    );
    // The failure at the window's edge still counts toward the next block.
    let start = 200 + SOURCE_WINDOW_SECS;
    let mut last = Vec::new();
    for i in 0..SOURCE_FAILURES as u64 - 1 {
        last = defense.failure(start + i, source, None);
    }
    assert!(matches!(
        &last[0],
        Action::Ban {
            reason: Reason::Source,
            ..
        }
    ));
    assert!(defense.bans.is_banned(&source.device));
    // DHCP hands the IP to other devices: it is only blocked for a while.
    assert!(!defense.bans.is_banned(&Device::Ip(source.ip)));
    assert_eq!(
        last[1],
        Action::Block {
            devices: vec![Device::Ip(source.ip)],
            secs: SOURCE_BLOCK_SECS
        }
    );
    assert!(defense.failure(start + 50, source, None).is_empty());
}

#[test]
fn a_block_more_than_a_day_after_the_first_starts_over() {
    let mut defense = Defense::default();
    let source = node(0x89_e92c_eee5);
    for round in [0, STRIKE_WINDOW_SECS + 10] {
        let mut last = Vec::new();
        for i in 0..SOURCE_FAILURES as u64 {
            last = defense.failure(round + i, source, None);
        }
        assert!(matches!(&last[0], Action::Block { devices, .. } if devices == &[source.device]));
    }
    assert!(defense.bans.banned.is_empty());
}

#[test]
fn a_second_lockout_within_a_day_disables_the_account_and_bans_every_contributor() {
    let mut defense = Defense::default();
    let (one, two) = (lan(3), node(0x12_3456_789a));
    defense.failure(0, one, Some("anna-k7f3"));
    defense.failure(1, two, Some("anna-k7f3"));
    defense.failure(2, lan(4), Some("ben-x2q9"));
    let first = defense.lockout(5, "anna-k7f3", Some(1000));
    assert_eq!(
        first[0],
        Action::Lockout {
            account: "anna-k7f3".into()
        }
    );
    assert!(!first.iter().any(|a| matches!(a, Action::Disable { .. })));
    // The same episode is reported once.
    assert!(defense.lockout(60, "anna-k7f3", Some(1000)).is_empty());
    let later = 5 + LOCKOUT_MINUTES * 60 + 1;
    let second = defense.lockout(later, "anna-k7f3", Some(1000));
    assert!(second.contains(&Action::Disable {
        account: "anna-k7f3".into()
    }));
    let Some(Action::Ban { devices, reason }) =
        second.iter().find(|a| matches!(a, Action::Ban { .. }))
    else {
        panic!("no ban: {second:?}");
    };
    assert_eq!(*reason, Reason::Lockout);
    assert_eq!(devices, &[one.device, two.device]);
    assert!(second.contains(&Action::Block {
        devices: vec![Device::Ip(one.ip)],
        secs: SOURCE_BLOCK_SECS
    }));
    assert!(!defense.bans.is_banned(&lan(4).device));
    assert!(defense.bans.banned.iter().all(|e| e.owner == Some(1000)));
}

#[test]
fn lockouts_a_day_apart_are_separate_first_strikes() {
    let mut defense = Defense::default();
    defense.lockout(0, "anna-k7f3", None);
    let next = defense.lockout(STRIKE_WINDOW_SECS + 1, "anna-k7f3", None);
    assert!(!next.iter().any(|a| matches!(a, Action::Disable { .. })));
}

#[test]
fn saving_merges_new_bans_into_the_helpers_latest_file() {
    let mut defense = Defense::default();
    let source = lan(9);
    for i in 0..SOURCE_FAILURES as u64 {
        defense.failure(i, source, None);
    }
    for i in 0..SOURCE_FAILURES as u64 {
        defense.failure(100 + i, source, None);
    }
    assert!(defense.bans.is_banned(&source.device));
    // Meanwhile the helper unbanned another device and an owner blocked one.
    let blocked = Entry {
        key: "zt:89e92ceee5".into(),
        reason: Reason::Owner,
        at: 50,
        owner: Some(1000),
    };
    let on_disk = Bans {
        banned: vec![blocked.clone()],
        strikes: vec![],
    };
    let mut saved = Bans::default();
    defense
        .persist(on_disk, |state| {
            saved.clone_from(state);
            Ok(())
        })
        .unwrap();
    assert!(saved.banned.contains(&blocked));
    assert!(saved.is_banned(&source.device));
    assert!(!saved.strikes.is_empty(), "strikes are kept");
    // Nothing new: an unban on disk stays unbanned.
    defense.reload(Bans::default());
    assert!(defense.bans.banned.is_empty());
    assert!(!defense.bans.strikes.is_empty());
}

#[test]
fn a_failed_ban_write_keeps_the_pending_ban_across_reloads() {
    let source = lan(9);
    let mut defense = Defense::default();
    defense.ban(&[source.device], Reason::Source, 200, None);

    let error = defense
        .persist(Bans::default(), |state| {
            assert!(state.is_banned(&source.device));
            Err(io::Error::other("synthetic publication error"))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);

    for _ in 0..2 {
        defense.reload(Bans::default());
        assert!(defense.bans.is_banned(&source.device));
    }

    defense
        .persist(Bans::default(), |state| {
            assert!(state.is_banned(&source.device));
            Ok(())
        })
        .unwrap();
    defense.reload(Bans::default());
    assert!(!defense.bans.is_banned(&source.device));
}

#[test]
fn waiting_devices_never_count_and_allowing_clears_strikes_and_failures() {
    use crate::audit::{CheckKind, Event};
    let source = lan(9);
    let waiting = Event::Check {
        kind: CheckKind::NewDevice,
        account: "anna-k7f3".into(),
        ip: source.ip,
        share: "photos".into(),
        device: Some(source.device),
        reason: None,
    };
    let mut defense = Defense::default();
    for i in 0..20 {
        if waiting.failed() {
            defense.failure(i, source, None);
        }
    }
    assert!(defense.bans.banned.is_empty() && defense.bans.strikes.is_empty());
    // Real failures leave a strike; Allow clears it and the failure count.
    for i in 0..SOURCE_FAILURES as u64 {
        defense.failure(i, source, None);
    }
    assert!(!defense.bans.strikes.is_empty());
    for i in 0..3 {
        defense.failure(100 + i, source, None);
    }
    assert!(defense.release(&source.device));
    assert!(defense.bans.strikes.is_empty());
    assert!(!defense.release(&source.device));
    // The next block is a first one again, not a ban.
    let mut last = Vec::new();
    for i in 0..SOURCE_FAILURES as u64 {
        last = defense.failure(200 + i, source, None);
    }
    assert!(matches!(last[0], Action::Block { .. }));
    assert!(defense.bans.banned.is_empty());
}

fn lockout_round(defense: &mut Defense, start: u64, source: Source, account: &str) -> Vec<Action> {
    let attempts = u64::from(crate::limits::LOCKOUT_ATTEMPTS);
    for i in 0..attempts {
        assert!(defense.failure(start + i, source, Some(account)).is_empty());
    }
    defense.lockout(start + attempts, account, Some(1000))
}

#[test]
fn prior_failures_within_source_window_block_before_a_second_lockout() {
    let mut defense = Defense::default();
    let source = lan(1);
    let prior = SOURCE_FAILURES - crate::limits::LOCKOUT_ATTEMPTS as usize - 1;
    for i in 0..prior as u64 {
        assert!(defense.failure(100 + i, source, None).is_empty());
    }

    let round1 = 160;
    let first = lockout_round(&mut defense, round1, source, "anna-k7f3");
    assert!(matches!(
        first.as_slice(),
        [Action::Lockout { .. }, Action::Save]
    ));

    let round2 = round1 + LOCKOUT_MINUTES * 60 + 60;
    assert!(round2 - 100 < SOURCE_WINDOW_SECS);
    assert_eq!(
        defense.failure(round2, source, Some("anna-k7f3")),
        vec![
            Action::Block {
                devices: vec![source.device, Device::Ip(source.ip)],
                secs: SOURCE_BLOCK_SECS,
            },
            Action::Save,
        ]
    );
    assert!(defense.bans.banned.is_empty());
}

#[test]
fn advancing_past_source_window_lets_two_lockouts_disable_and_ban() {
    let mut defense = Defense::default();
    let source = lan(1);
    for i in 0..4 {
        assert!(defense.failure(100 + i, source, None).is_empty());
    }

    let step = SOURCE_WINDOW_SECS + 60;
    let round1 = 100 + step;
    let first = lockout_round(&mut defense, round1, source, "anna-k7f3");
    assert!(matches!(
        first.as_slice(),
        [Action::Lockout { .. }, Action::Save]
    ));

    let round2 = round1 + step;
    assert!(round2 - round1 < STRIKE_WINDOW_SECS);
    defense.prune(round2);
    assert!(defense.failures.is_empty());
    assert_eq!(defense.contributors["anna-k7f3"].len(), 1);
    let second = lockout_round(&mut defense, round2, source, "anna-k7f3");
    assert_eq!(
        second,
        vec![
            Action::Lockout {
                account: "anna-k7f3".into(),
            },
            Action::Disable {
                account: "anna-k7f3".into(),
            },
            Action::Ban {
                devices: vec![source.device],
                reason: Reason::Lockout,
            },
            Action::Block {
                devices: vec![Device::Ip(source.ip)],
                secs: SOURCE_BLOCK_SECS,
            },
            Action::Save,
        ]
    );
    assert!(defense.bans.is_banned(&source.device));
    assert!(!defense.bans.is_banned(&Device::Ip(source.ip)));
}
