use std::{
    cell::Cell,
    os::unix::{fs::symlink, process::ExitStatusExt},
    process::{ExitStatus, Output},
};

use super::{CLEAN_MOUNTS, clean_mounts, scratch};
use crate::permissions::elevated::remove::*;

fn fake_output(code: i32, stderr: &[u8]) -> Output {
    let status = ExitStatus::from_raw(code << 8);
    assert_eq!(status.code(), Some(code));
    Output {
        status,
        stdout: Vec::new(),
        stderr: stderr.to_vec(),
    }
}

#[test]
fn remove_verified_target_refuses_mount_id_mismatch_on_target_and_mid_traversal() {
    let stage = scratch();

    // Same-device file bind mount caught atomically by parent/target mount_id mismatch.
    let file = stage.path().join("bind-file");
    fs::write(&file, b"keep-file").unwrap();
    let file_seen = Seen::of(&file).unwrap();
    let file_ino = file.metadata().unwrap().ino();
    let err = remove_verified_target_using(
        &file,
        file_seen,
        clean_mounts,
        |fd| {
            Ok(if fd.metadata()?.ino() == file_ino {
                99
            } else {
                1
            })
        },
        |parent, name| open_directory(&proc_fd_child(parent, name)),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );
    assert_eq!(fs::read(&file).unwrap(), b"keep-file");

    // Same-device bind mount moved in mid-traversal (same st_dev, clean upfront mountinfo).
    let tree = stage.path().join("tree");
    let bind_sub = tree.join("moved-in-bind");
    fs::create_dir_all(&bind_sub).unwrap();
    let protected = bind_sub.join("secret.txt");
    fs::write(&protected, b"untouched").unwrap();
    let tree_seen = Seen::of(&tree).unwrap();
    let bind_ino = bind_sub.metadata().unwrap().ino();

    let err = remove_verified_target_using(
        &tree,
        tree_seen,
        clean_mounts,
        |fd| {
            Ok(if fd.metadata()?.ino() == bind_ino {
                77
            } else {
                1
            })
        },
        |parent, name| open_directory(&proc_fd_child(parent, name)),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Contains a mounted filesystem"),
        "{err}"
    );
    assert_eq!(fs::read(&protected).unwrap(), b"untouched");

    // Mount ID mismatch right after open_directory on the target directory itself.
    let calls = Cell::new(0usize);
    let err = remove_verified_target_using(
        &tree,
        tree_seen,
        clean_mounts,
        |_| {
            let n = calls.get();
            calls.set(n + 1);
            // Calls 0 & 1 are parent_dir & target (match); call 2 is post-open_directory dir.
            Ok(if n < 2 { 1 } else { 88 })
        },
        |parent, name| open_directory(&proc_fd_child(parent, name)),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Mount points are not removed"),
        "{err}"
    );
    assert_eq!(fs::read(&protected).unwrap(), b"untouched");
}

#[test]
fn remove_verified_target_refuses_reopen_seen_swap_and_check_dir_mounts_rejects_inner() {
    let stage = scratch();
    let target = stage.path().join("victim-dir");
    let aside = stage.path().join("moved-aside");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("orig"), b"orig").unwrap();
    let seen = Seen::of(&target).unwrap();

    // Deterministically swap `target` for a new directory between O_PATH verify and open_directory.
    let err = remove_verified_target_using(
        &target,
        seen,
        clean_mounts,
        real_mount_id,
        |parent, name| {
            fs::rename(&target, &aside)?;
            fs::create_dir(&target)?;
            fs::write(target.join("swapped"), b"keep")?;
            open_directory(&proc_fd_child(parent, name))
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("Changed since the error"), "{err}");
    assert_eq!(fs::read(target.join("swapped")).unwrap(), b"keep");
    assert_eq!(fs::read(aside.join("orig")).unwrap(), b"orig");

    // Direct check_dir_mounts verification for both exact and inner mounts.
    let raw = format!(
        "{}22 21 8:1 /other {}/sub rw - ext4 /dev/sda1 rw\n",
        String::from_utf8_lossy(CLEAN_MOUNTS),
        target.display()
    );
    let mounts = parse_mounts(&target, Ok(raw.into_bytes())).unwrap();
    let inner_err = check_dir_mounts(&target, &mounts).unwrap_err();
    assert!(
        inner_err
            .to_string()
            .contains("Contains a mounted filesystem"),
        "{inner_err}"
    );
    let exact_err = check_dir_mounts(&target.join("sub"), &mounts).unwrap_err();
    assert!(
        exact_err
            .to_string()
            .contains("Mount points are not removed"),
        "{exact_err}"
    );
}

#[test]
fn remove_elevated_with_helper_rejects_empty_oversized_and_invalid_before_runner() {
    let stage = scratch();
    let helper = Path::new("/run/current-system/sw/libexec/stilra-files-remove");
    let ok_helper = |p: &Path| Ok(p.to_path_buf());

    // Empty items returns Ok(()) without invoking runner or verify_helper.
    let invoked = Cell::new(false);
    remove_elevated_with_helper_using(
        helper,
        &[],
        |_| {
            invoked.set(true);
            Ok(helper.to_path_buf())
        },
        clean_mounts,
        real_mount_id,
        |_, _| {
            invoked.set(true);
            Ok(fake_output(0, b""))
        },
    )
    .unwrap();
    assert!(!invoked.get());

    // Too many items (> MAX_HELPER_TARGETS) fails BEFORE invoking runner.
    let dash_file = stage.path().join("-rf");
    let colon_file = stage.path().join("a:b");
    fs::write(&dash_file, b"1").unwrap();
    fs::write(&colon_file, b"2").unwrap();
    let dash_seen = Seen::of(&dash_file).unwrap();
    let colon_seen = Seen::of(&colon_file).unwrap();

    let oversized = vec![(dash_file.clone(), dash_seen); MAX_HELPER_TARGETS + 1];
    let invoked = Cell::new(false);
    let err = remove_elevated_with_helper_using(
        helper,
        &oversized,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |_, _| {
            invoked.set(true);
            Ok(fake_output(0, b""))
        },
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(!invoked.get());

    // Pre-validation failures (changed Seen, ancestor symlink, mount point) fail BEFORE runner.
    let real_dir = stage.path().join("real-dir");
    let link_dir = stage.path().join("link-dir");
    fs::create_dir(&real_dir).unwrap();
    let nested = real_dir.join("item");
    fs::write(&nested, b"3").unwrap();
    let nested_seen = Seen::of(&nested).unwrap();
    symlink(&real_dir, &link_dir).unwrap();

    let bad_cases: &[(&Path, Seen, &str)] = &[
        (&dash_file, colon_seen, "Changed since the error"),
        (&link_dir.join("item"), nested_seen, ""),
        (
            Path::new("/proc"),
            Seen::of(Path::new("/proc")).unwrap(),
            "Mount points are not removed",
        ),
    ];
    for &(path, seen, expected) in bad_cases {
        let invoked = Cell::new(false);
        let err = remove_elevated_with_helper_using(
            helper,
            &[(path.to_path_buf(), seen)],
            ok_helper,
            clean_mounts,
            real_mount_id,
            |_, _| {
                invoked.set(true);
                Ok(fake_output(0, b""))
            },
        )
        .unwrap_err();
        assert!(!invoked.get(), "runner invoked for {path:?}");
        if !expected.is_empty() {
            assert!(err.to_string().contains(expected), "{path:?}: {err}");
        }
    }
}

#[test]
fn remove_elevated_with_helper_passes_exact_argv_and_maps_exit_codes() {
    let stage = scratch();
    let helper = Path::new("/run/current-system/sw/libexec/stilra-files-remove");
    let ok_helper = |p: &Path| Ok(p.to_path_buf());
    let dash_file = stage.path().join("-rf");
    let colon_file = stage.path().join("a:b");
    fs::write(&dash_file, b"1").unwrap();
    fs::write(&colon_file, b"2").unwrap();
    let dash_seen = Seen::of(&dash_file).unwrap();
    let colon_seen = Seen::of(&colon_file).unwrap();
    let items = vec![
        (dash_file.clone(), dash_seen),
        (colon_file.clone(), colon_seen),
    ];

    // Valid items pass exact argv layout including leading-dash and colon filenames.
    let mut seen_helper = None;
    let mut seen_args = Vec::new();
    remove_elevated_with_helper_using(
        helper,
        &items,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |h, args| {
            seen_helper = Some(h.to_path_buf());
            seen_args = args.to_vec();
            Ok(fake_output(0, b""))
        },
    )
    .unwrap();
    assert_eq!(seen_helper.as_deref(), Some(helper));
    assert_eq!(
        seen_args,
        vec![
            OsString::from("--"),
            OsString::from(dash_seen.encode()),
            dash_file.as_os_str().to_os_string(),
            OsString::from(colon_seen.encode()),
            colon_file.as_os_str().to_os_string(),
        ]
    );

    // Exit code mapping: 126, 127, non-zero with stderr, non-zero with empty stderr.
    let err_126 = remove_elevated_with_helper_using(
        helper,
        &items,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |_, _| Ok(fake_output(126, b"")),
    )
    .unwrap_err();
    assert_eq!(err_126.kind(), io::ErrorKind::Interrupted);
    assert_eq!(err_126.to_string(), "Authentication was dismissed");

    let err_127 = remove_elevated_with_helper_using(
        helper,
        &items,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |_, _| Ok(fake_output(127, b"")),
    )
    .unwrap_err();
    assert_eq!(err_127.to_string(), "Administrator authentication failed");

    let err_stderr = remove_elevated_with_helper_using(
        helper,
        &items,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |_, _| Ok(fake_output(1, b"  helper refused target \n")),
    )
    .unwrap_err();
    assert_eq!(err_stderr.to_string(), "helper refused target");

    let err_empty = remove_elevated_with_helper_using(
        helper,
        &items,
        ok_helper,
        clean_mounts,
        real_mount_id,
        |_, _| Ok(fake_output(1, b"   \n")),
    )
    .unwrap_err();
    assert_eq!(err_empty.to_string(), "Administrator delete failed");
}
