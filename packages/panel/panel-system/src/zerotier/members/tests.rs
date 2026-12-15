use super::*;

const NETWORK: &str = "8056c2e21c000001";
const LOCAL: &str = "8056c2e21c";
const SELF: &str = r#"{"deviceId":"8056c2e21c","authorized":true,"addresses":[]}"#;

fn snapshot(members: &str) -> String {
    format!(r#"{{"networkId":"{NETWORK}","updatedAt":100,"members":[{members}]}}"#)
}

#[test]
fn excludes_local_and_unapproved_members_and_keeps_offline_devices() {
    let raw = snapshot(&format!(
        r#"{SELF},
        {{"deviceId":"aabbccddee","authorized":true,"name":" Studio ","addresses":["10.1.0.2","fd00::2"],"online":false}},
        {{"deviceId":"1122334455","authorized":true,"addresses":[],"online":true}},
        {{"deviceId":"1111111111","authorized":false}}"#
    ));
    let (updated, devices) = directory(raw.as_bytes(), NETWORK, "8056C2E21C", 100_000).unwrap();
    assert_eq!(updated, 100);
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].name, "Studio");
    assert_eq!(devices[0].addresses, ["10.1.0.2", "fd00::2"]);
    assert_eq!(devices[1].name, "1122334455");
    assert!(devices.iter().all(|device| device.online.is_none()));
}

#[test]
fn empty_requires_verified_local_membership_and_valid_time() {
    let raw = snapshot(SELF);
    assert_eq!(
        directory(raw.as_bytes(), NETWORK, LOCAL, 100),
        Some((100, vec![]))
    );
    assert!(directory(raw.as_bytes(), NETWORK, LOCAL, 99).is_none());
    assert!(directory(raw.as_bytes(), "0000000000000001", LOCAL, 100).is_none());
    for invalid in [
        snapshot(""),
        raw.replace("true", "false"),
        raw.replace("true", "1"),
        raw.replace("100", "0"),
        snapshot(&format!("{SELF},{SELF}")),
        snapshot(&format!(
            r#"{SELF},{{"deviceId":"0000000001","authorized":true,"networkId":"0000000000000001","addresses":[]}}"#
        )),
        snapshot(&format!(
            r#"{SELF},{{"deviceId":"0000000001","authorized":true,"addresses":["not an address"]}}"#
        )),
    ] {
        assert!(directory(invalid.as_bytes(), NETWORK, LOCAL, 100).is_none());
    }
}

#[test]
fn reloads_atomic_replacements_and_rejects_symlinks_and_oversized_files() {
    use std::{fs, os::unix::fs::symlink};
    let root = std::env::temp_dir().join(format!("panel-member-directory-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let target = root.join(format!("{NETWORK}.json"));
    let pending = root.join("pending");
    assert!(read(&root, NETWORK).is_none());
    fs::write(&target, b"old").unwrap();
    fs::write(&pending, snapshot(SELF)).unwrap();
    assert_eq!(read(&root, NETWORK).unwrap(), b"old");
    fs::rename(&pending, &target).unwrap();
    assert_eq!(read(&root, NETWORK).unwrap(), snapshot(SELF).as_bytes());
    fs::rename(&target, &pending).unwrap();
    symlink(&pending, &target).unwrap();
    assert!(read(&root, NETWORK).is_none());
    fs::rename(&pending, &target).unwrap();
    fs::File::create(&target)
        .unwrap()
        .set_len((1 << 20) + 1)
        .unwrap();
    assert!(read(&root, NETWORK).is_none());
    fs::remove_dir_all(&root).unwrap();
}
