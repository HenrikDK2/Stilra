use super::{virtual_fs::is_virtual_fs_in, *};
use std::os::unix::fs::symlink;
use stilra_os::file_tree::Stage;

#[test]
fn gvfsd_fuse_mount_is_visible_and_classified_as_phone() {
    let runtime = Path::new("/run/user/1000");
    let mounts = stilra_os::mountinfo::parse(
        b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
          88 21 0:55 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
          89 21 0:56 / /tmp/other-gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
    )
    .collect();

    let drives = group_in(mounts, &[], Some(runtime));
    assert_eq!(drives.len(), 2);

    let phone = drives
        .iter()
        .find(|drive| drive.kind_in(Some(runtime)) == DeviceKind::Phone)
        .expect("gvfsd-fuse mount should be visible as Phone");
    assert_eq!(phone.points, [PathBuf::from("/run/user/1000/gvfs")]);
    assert_eq!(phone.name, "Phone");

    let system = drives
        .iter()
        .find(|drive| drive.kind_in(Some(runtime)) == DeviceKind::System)
        .expect("root mount should be System");
    assert_eq!(system.name, "System");

    let usb = Drive {
        removable: true,
        ..system.clone()
    };

    let mut usb_only = usb;
    usb_only.points = vec![PathBuf::from("/run/media/me/USB")];
    assert_eq!(usb_only.kind_in(Some(runtime)), DeviceKind::Usb);

    usb_only.removable = false;
    assert_eq!(usb_only.kind_in(Some(runtime)), DeviceKind::Drive);
}

#[test]
fn is_virtual_fs_detects_fuse_and_gvfs_paths() {
    let runtime = Path::new("/run/user/1000");
    let mountinfo = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
        88 21 0:55 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
        90 21 0:57 / /mnt/ssh rw - fuse.sshfs user@host:/ rw\n";

    assert!(is_virtual_fs_in(
        Path::new("/run/user/1000/gvfs/mtp:host=Pixel/DCIM/a.jpg"),
        mountinfo,
        Some(runtime),
    ));
    assert!(is_virtual_fs_in(
        Path::new("/mnt/ssh/notes.txt"),
        mountinfo,
        Some(runtime),
    ));
    assert!(!is_virtual_fs_in(
        Path::new("/home/user/notes.txt"),
        mountinfo,
        Some(runtime),
    ));
}

#[test]
fn loop_and_subtree_mounts_are_hidden_under_media() {
    let mounts = stilra_os::mountinfo::parse(
        b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
          22 21 7:0 / /media/loop rw - ext4 /dev/loop0 rw\n\
          23 21 8:1 /sub /mnt/bind rw - ext4 /dev/sda1 rw\n\
          24 21 8:17 / /media/usb rw - vfat /dev/sdb1 rw\n\
          25 21 8:18 /@data /media/data rw - btrfs /dev/sdb2 rw\n",
    )
    .collect::<Vec<_>>();

    assert!(visible_in(&mounts[0], &[], None));
    assert!(!visible_in(&mounts[1], &[], None));
    assert!(!visible_in(&mounts[2], &[], None));
    assert!(visible_in(&mounts[3], &[], None));
    assert!(!visible_in(&mounts[3], &["/media/usb".into()], None));
    assert!(visible_in(&mounts[4], &[], None));
}

#[test]
fn virtual_fs_recognizes_plain_fuse_and_fuseblk_but_not_nested_native_mounts() {
    let mounts = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
        22 21 0:55 / /fuse-fixture rw - fuse test rw\n\
        23 22 8:2 / /fuse-fixture/native rw - ext4 /dev/sda2 rw\n\
        24 21 8:3 / /fuseblk-fixture rw - fuseblk /dev/sda3 rw\n";

    assert!(is_virtual_fs_in(
        Path::new("/fuse-fixture/file"),
        mounts,
        None
    ));
    assert!(is_virtual_fs_in(
        Path::new("/fuseblk-fixture/file"),
        mounts,
        None
    ));
    assert!(!is_virtual_fs_in(
        Path::new("/fuse-fixture/native/file"),
        mounts,
        None,
    ));
    assert!(!is_virtual_fs_in(
        Path::new("/fuse-fixture-other/file"),
        mounts,
        None
    ));
}

#[test]
fn nested_missing_destination_resolves_symlinked_mount_ancestor() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".virtual-fs-").unwrap();
    let mount = stage.path().join("mount");
    let alias = stage.path().join("alias");
    fs::create_dir(&mount).unwrap();
    symlink(&mount, &alias).unwrap();
    let mounts = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         22 21 0:55 / {} rw - fuse.sshfs fixture rw\n",
        mount.canonicalize().unwrap().display(),
    );

    assert!(is_virtual_fs_in(
        &alias.join("missing/nested/file"),
        mounts.as_bytes(),
        None,
    ));
}
