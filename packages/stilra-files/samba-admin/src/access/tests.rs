use super::*;
use stilra_os_files::file_tree::Stage;

#[test]
fn a_removed_person_leaves_no_pinned_or_waiting_device() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-access-").unwrap();
    let path = stage.path().join("waiting.json");
    forget_in(&path, "anna-k7f3").unwrap();
    assert!(!path.exists());
    let device = Device::Mac([2, 0, 0, 0, 0, 1]);
    let mut pins: Pins = [
        ("anna-k7f3".into(), vec![device]),
        ("bob-2222".into(), vec![device]),
    ]
    .into();
    write(&path, devices::encode_pins(&pins)).unwrap();
    forget_in(&path, "anna-k7f3").unwrap();
    pins.remove("anna-k7f3");
    assert_eq!(devices::decode_pins(&read(&path).unwrap()), Some(pins));
    std::fs::write(&path, "damaged").unwrap();
    assert_eq!(forget_in(&path, "anna-k7f3"), Err(Error::Unavailable));
}

#[test]
fn attempts_go_with_their_share_and_owner() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-access-").unwrap();
    let path = stage.path().join("attempts.json");
    let tried = |owner, share: &str| attempt::Attempt {
        owner,
        share: share.into(),
        peer: "192.0.2.7".parse().unwrap(),
        at: 1,
        reason: attempt::Reason::WrongPassword,
    };
    let list = [
        tried(1000, "photos"),
        tried(1000, "music"),
        tried(1000, ""),
        tried(1001, "photos"),
    ];
    write(&path, Some(attempt::encode(&list))).unwrap();
    keep_attempts_in(&path, 1000, &["music".into()]).unwrap();
    assert_eq!(attempt::decode(&read(&path).unwrap()).unwrap(), list[1..]);
}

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

#[test]
fn damaged_waiting_list_is_never_replaced_on_settlement() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".waiting-").unwrap();
    let path = stage.path().join("waiting.json");
    let device = Device::Mac([2, 0, 0, 0, 0, 1]);
    std::fs::write(&path, "damaged").unwrap();
    let result = settle_in(&path, &Pins::new(), None, device, false);
    assert_eq!(std::fs::read(&path).unwrap(), b"damaged");
    assert_eq!(result, Err(Error::Unavailable));
    std::fs::remove_file(&path).unwrap();
    settle_in(&path, &Pins::new(), None, device, false).unwrap();
    assert_eq!(
        devices::decode_pins(&read(&path).unwrap()),
        Some(Pins::new())
    );
}
