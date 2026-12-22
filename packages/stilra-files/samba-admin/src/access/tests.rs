use super::*;

#[test]
fn lifting_a_ban_keeps_other_owners_bans() {
    let device = Device::Mac([2, 0, 0, 0, 0, 1]);
    let entry = |owner| devices::Entry {
        key: device.to_string(),
        reason: devices::Reason::Source,
        at: 1,
        owner,
    };
    let mut bans = Bans {
        banned: vec![entry(None), entry(Some(1000)), entry(Some(1001))],
        strikes: vec![],
    };
    lift(&mut bans, device, 1000);
    assert_eq!(bans.banned.len(), 1);
    assert_eq!(bans.banned[0].owner, Some(1001));
}

#[expect(
    clippy::redundant_clone,
    reason = "perf-ok: security code left unchanged; clone kept as reviewed"
)]
#[test]
fn a_password_free_block_needs_a_device_that_tried_the_callers_people() {
    let mine = Device::Mac([2, 0, 0, 0, 0, 1]);
    let theirs = Device::Mac([2, 0, 0, 0, 0, 2]);
    let pins: Pins = [("anna-k7f3".into(), vec![mine])].into();
    let mut waiting: Pins = [
        ("anna-k7f3".into(), vec![theirs]),
        ("bob-2222".into(), vec![theirs, mine]),
    ]
    .into();
    let own = ["anna-k7f3".to_string()];
    let stranger = Device::ZeroTier(0x12_3456_789a);
    assert_eq!(
        answer(&pins, &mut waiting.clone(), Some(&own), stranger, true),
        Err(Error::Denied)
    );
    let bobs = ["bob-2222".to_string()];
    let only_bob: Pins = [("bob-2222".into(), vec![theirs])].into();
    assert_eq!(
        answer(
            &Pins::new(),
            &mut only_bob.clone(),
            Some(&own),
            theirs,
            true
        ),
        Err(Error::Denied)
    );
    // Only the caller's waiting entries are answered.
    answer(&pins, &mut waiting, Some(&own), theirs, true).unwrap();
    assert!(!waiting.contains_key("anna-k7f3"));
    assert_eq!(waiting["bob-2222"], [theirs, mine]);
    answer(&pins, &mut waiting, Some(&bobs), mine, true).unwrap();
    assert_eq!(waiting["bob-2222"], [theirs]);
}

#[test]
fn unreadable_trust_is_refused_not_replaced_by_an_empty_list() {
    assert_eq!(load(b"").unwrap(), Vec::new());
    assert_eq!(load(b"{\"private\":[]}").unwrap(), Vec::new());
    assert!(matches!(
        load(b"{\"private\":[{\"x\":1}]}"),
        Err(Error::Unavailable)
    ));
    assert!(matches!(load(b"garbage"), Err(Error::Unavailable)));
}
