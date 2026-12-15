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
    assert!(defense.bans.is_banned(&Device::Ip(source.ip)));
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
    let first = defense.lockout(5, "anna-k7f3");
    assert_eq!(
        first[0],
        Action::Lockout {
            account: "anna-k7f3".into()
        }
    );
    assert!(!first.iter().any(|a| matches!(a, Action::Disable { .. })));
    // The same episode is reported once.
    assert!(defense.lockout(60, "anna-k7f3").is_empty());
    let later = 5 + LOCKOUT_MINUTES * 60 + 1;
    let second = defense.lockout(later, "anna-k7f3");
    assert!(second.contains(&Action::Disable {
        account: "anna-k7f3".into()
    }));
    let Some(Action::Ban { devices, reason }) =
        second.iter().find(|a| matches!(a, Action::Ban { .. }))
    else {
        panic!("no ban: {second:?}");
    };
    assert_eq!(*reason, Reason::Lockout);
    assert_eq!(devices, &[one.device, Device::Ip(one.ip), two.device]);
    assert!(!defense.bans.is_banned(&lan(4).device));
}

#[test]
fn lockouts_a_day_apart_are_separate_first_strikes() {
    let mut defense = Defense::default();
    defense.lockout(0, "anna-k7f3");
    let next = defense.lockout(STRIKE_WINDOW_SECS + 1, "anna-k7f3");
    assert!(!next.iter().any(|a| matches!(a, Action::Disable { .. })));
}

#[test]
fn owner_blocks_are_permanent_and_persisted() {
    let mut defense = Defense::default();
    let actions = defense.block(7, &[Device::ZeroTier(1)]);
    assert_eq!(actions.last(), Some(&Action::Save));
    assert_eq!(defense.bans.banned[0].reason, Reason::Owner);
    assert!(defense.bans.encode().is_some());
}
