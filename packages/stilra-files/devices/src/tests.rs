#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{virtual_fs::is_virtual_fs_in, *};
use std::os::unix::fs::symlink;
use stilra_os_files::file_tree::Stage;

#[test]
fn empty_gvfs_bridge_is_not_a_device() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".gvfs-").unwrap();
    let runtime = stage.path();
    let bridge = runtime.join("gvfs");
    fs::create_dir(&bridge).unwrap();
    let info = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
         88 21 0:55 / {} rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
        bridge.display()
    );
    let scan = |hidden: &[String]| {
        group_in(
            stilra_os_files::mountinfo::parse(info.as_bytes()).collect(),
            hidden,
            Some(runtime),
        )
    };
    let drives = scan(&[]);
    assert_eq!(drives.len(), 1);
    let phone = bridge.join("mtp:host=Pixel");
    fs::create_dir(&phone).unwrap();
    let connected = scan(&[]);
    let row = connected
        .iter()
        .find(|drive| drive.kind() == DeviceKind::Phone)
        .unwrap();
    assert_eq!(row.points, std::slice::from_ref(&phone));
    assert_eq!(scan(&[phone.display().to_string()]).len(), 1);
    fs::remove_dir(&phone).unwrap();
    assert_eq!(scan(&[]).len(), 1);
    fs::create_dir(&phone).unwrap();
    fs::create_dir(bridge.join("afc:host=iPhone")).unwrap();
    fs::create_dir(bridge.join("smb-share:server=nas")).unwrap();
    assert_eq!(
        scan(&[])
            .iter()
            .filter(|drive| drive.kind() == DeviceKind::Phone)
            .count(),
        2
    );

    let system = drives
        .iter()
        .find(|drive| drive.kind() == DeviceKind::System)
        .expect("root mount should be System");
    assert_eq!(system.name, "System");

    let usb = Drive {
        removable: true,
        ..system.clone()
    };

    let mut usb_only = usb;
    usb_only.points = vec![PathBuf::from("/run/media/me/USB")];
    assert_eq!(usb_only.kind(), DeviceKind::Usb);

    usb_only.removable = false;
    assert_eq!(usb_only.kind(), DeviceKind::Drive);
}

#[test]
fn mounted_share_keeps_decoded_labels_separate_from_private_mount_path() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".gvfs-").unwrap();
    let runtime = stage.path();
    let bridge = runtime.join("gvfs");
    let point = bridge.join("smb-share:server=NAS%20on%20LAN,share=Work%20on%20site,user=alice");
    fs::create_dir_all(&point).unwrap();
    let info = format!(
        "88 21 0:55 / {} rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
        bridge.display()
    );
    let drives = group_in(
        stilra_os_files::mountinfo::parse(info.as_bytes()).collect(),
        &[],
        Some(runtime),
    );

    assert_eq!(drives.len(), 1);
    let drive = &drives[0];
    assert_eq!(drive.gvfs, Some(GvfsDeviceType::Smb));
    assert_eq!(drive.points, [point]);
    assert_eq!(drive.name, "Work on site on NAS on LAN");
    let label = drive.smb.as_ref().unwrap();
    assert_eq!(label.share, "Work on site");
    assert_eq!(label.server, "NAS on LAN");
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
    let mounts = stilra_os_files::mountinfo::parse(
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

#[test]
fn either_virtual_matches_both_single_checks() {
    let runtime = stilra_os_api::xdg::runtime_dir().unwrap_or_else(|| "/run/user/0".into());
    let paths = [
        Path::new("/home/user/notes.txt").to_path_buf(),
        Path::new("/tmp").to_path_buf(),
        runtime.join("gvfs/mtp:host=Pixel/a.jpg"),
    ];
    for first in &paths {
        for second in &paths {
            assert_eq!(
                is_either_virtual_fs(first, second),
                is_virtual_fs(first) || is_virtual_fs(second),
                "{first:?} {second:?}"
            );
        }
    }
}

#[test]
fn mounted_smb_share_uses_drive_kind_and_readable_name() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".stilra-smb-").unwrap();
    let bridge = stage.path().join("gvfs");
    fs::create_dir_all(bridge.join("smb-share:server=nas,share=family%20photos,user=alice"))
        .unwrap();
    let devices = gvfs::mounted_devices(&bridge);
    let drive = Drive {
        gvfs: Some(devices[0].device_type),
        ..Default::default()
    };

    assert_eq!(devices[0].name, "family photos on nas");
    assert_eq!(drive.kind(), DeviceKind::Drive);
}
