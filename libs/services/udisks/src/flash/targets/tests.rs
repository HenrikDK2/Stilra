use super::*;

#[test]
fn protected_covers_all_system_mounts_and_allows_removable_media() {
    for path in [
        "/",
        "/boot",
        "/boot/efi",
        "/efi",
        "/home",
        "/home/user",
        "/nix",
        "/nix/store",
        "/usr",
        "/usr/local",
        "/var",
        "/var/log",
        "/etc",
        "/etc/nixos",
        "/opt",
        "/srv",
        "/root",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
    ] {
        assert!(
            protected(Path::new(path)),
            "{path} must be protected from flashing"
        );
    }

    for removable in ["/run/media/user/USB", "/mnt/usb", "/media/disk", "/var2"] {
        assert!(
            !protected(Path::new(removable)),
            "{removable} should not be classified as a system mount"
        );
    }
}

#[test]
fn swap_devices_from_extracts_partitions_files_and_fails_closed() {
    let table = b"Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n\
                  /dev/sda2                               partition\t8388604\t\t0\t\t-2\n\
                  /mnt/my\\040usb/swapfile                 file\t\t2097148\t\t0\t\t-3\n";

    let mut seen = Vec::new();
    let devices = swap_devices_from(table, |path, is_partition| {
        seen.push((path.to_path_buf(), is_partition));
        Ok(if is_partition { [8, 2] } else { [8, 17] })
    })
    .unwrap();

    assert_eq!(devices, vec![[8, 2], [8, 17]]);
    assert_eq!(
        seen,
        vec![
            (PathBuf::from("/dev/sda2"), true),
            (PathBuf::from("/mnt/my usb/swapfile"), false),
        ]
    );

    // Failing resolver (e.g. unidentifiable live swap device) must fail closed.
    let err = swap_devices_from(table, |_, _| Err(io::Error::other("stat failed")));
    assert!(err.is_err());

    // Malformed /proc/swaps line must fail closed.
    let malformed = b"Filename Type Size Used Priority\n/dev/sda2\n";
    assert!(swap_devices_from(malformed, |_, _| Ok([8, 2])).is_err());

    // Empty or headerless /proc/swaps must fail closed.
    assert!(swap_devices_from(b"", |_, _| Ok([8, 2])).is_err());
    assert!(swap_devices_from(b"/dev/sda2 partition 1024 0 -2\n", |_, _| Ok([8, 2])).is_err());
}

#[test]
fn swapfile_on_non_protected_btrfs_zfs_or_bcachefs_mount_is_protected() {
    let swaps = b"Filename Type Size Used Priority\n/mnt/usb/swapfile file 2097148 0 -2\n";

    // Swapfile on a removable Btrfs mount (anonymous dev 0:42) must trigger Btrfs scanning.
    let btrfs_mounts = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                         42 21 0:42 / /mnt/usb rw - btrfs /dev/sdb1 rw\n";
    let (system, btrfs) = collect_protected_devices(btrfs_mounts, swaps, |_, _| Ok([0, 42]))
        .unwrap()
        .expect("btrfs returns device set with btrfs=true");
    assert!(btrfs, "btrfs swapfile on /mnt/usb must set btrfs = true");
    assert!(system.contains(&[0, 42]));

    // Swapfile on a removable ZFS or bcachefs mount must fail closed (Ok(None)).
    for fs_type in ["zfs", "bcachefs"] {
        let mounts = format!(
            "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
             42 21 0:42 / /mnt/usb rw - {fs_type} pool/usb rw\n"
        );
        let result =
            collect_protected_devices(mounts.as_bytes(), swaps, |_, _| Ok([0, 42])).unwrap();
        assert!(
            result.is_none(),
            "{fs_type} swapfile on /mnt/usb must fail closed"
        );
    }
}

#[test]
fn invalid_mount_snapshots_cannot_leave_the_system_unprotected() {
    let swaps = b"Filename Type Size Used Priority\n";
    for snapshot in [
        b"".as_slice(),
        b"broken\n",
        b"42 21 8:17 / /mnt/usb rw - ext4 /dev/sdb1 rw\n",
    ] {
        assert!(collect_protected_devices(snapshot, swaps, |_, _| unreachable!()).is_err());
    }
}

#[test]
fn a_zero_device_number_requires_the_isolated_regular_file_fixture() {
    assert!(!regular_file_fixture());
    assert!(!kernel_eligible(0, &BTreeSet::new()));
}
