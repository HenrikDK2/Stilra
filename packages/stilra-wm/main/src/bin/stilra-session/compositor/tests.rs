use super::{Identity, choose};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn identity(uid: u32, groups: &[u32]) -> Identity {
    let groups = groups
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    Identity::parse(&format!(
        "Name:\tstilra-session\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\nGid:\t100\t100\t100\t100\n\
         Groups:\t{groups}\n"
    ))
    .unwrap()
}

#[test]
fn the_wrapper_wins_only_when_present() {
    let dir = std::env::temp_dir().join(format!("stilra-session-wm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wrapper = dir.join("stilra-wm");
    let sibling = PathBuf::from("/nix/store/x/bin/stilra-wm");

    let missing = choose(&wrapper, sibling.clone(), None);
    assert!(!missing.wrapper);
    assert_eq!(missing.path, sibling);

    std::os::unix::fs::symlink(Path::new("/nonexistent"), &wrapper).unwrap();
    let present = choose(&wrapper, sibling, Some(identity(1000, &[])));
    assert!(present.wrapper);
    assert_eq!(present.path, wrapper);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_user_outside_the_wrapper_group_starts_the_store_compositor() {
    let dir = std::env::temp_dir().join(format!("stilra-session-grp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wrapper = dir.join("stilra-wm");
    std::fs::write(&wrapper, "").unwrap();
    // u+rx,g+x: neither the file's owner nor its group can be a made-up identity.
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o510)).unwrap();
    let sibling = PathBuf::from("/nix/store/x/bin/stilra-wm");

    let outsider = choose(
        &wrapper,
        sibling.clone(),
        Some(identity(4_000_000, &[4_000_001])),
    );
    assert!(!outsider.wrapper);
    assert_eq!(outsider.path, sibling);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn exec_bits_follow_owner_then_group_then_others() {
    let member = identity(1000, &[100, 27]);
    assert!(member.may_execute(0o510, 0, 100));
    assert!(member.may_execute(0o510, 0, 27));
    assert!(!member.may_execute(0o510, 0, 0));
    assert!(member.may_execute(0o511, 0, 0));
    // The owner class wins even when the group would allow it.
    assert!(!member.may_execute(0o410, 1000, 100));
    // Effective Gid counts as a group.
    assert!(identity(1000, &[]).may_execute(0o510, 0, 100));
    assert!(identity(0, &[]).may_execute(0o500, 0, 0));
    assert!(Identity::parse("Uid:\t1\n").is_none());
}
