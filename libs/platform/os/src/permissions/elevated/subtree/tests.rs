use std::{
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

use super::*;
use crate::permissions::elevated::{O_DIRECTORY, verified_elevated_chown_target};

fn single_dev_temp_dir(label: &str) -> PathBuf {
    let suffix = format!(
        "stilra-elev-{label}-{}-{}",
        std::process::id(),
        crate::random::hex(4).unwrap()
    );
    for base in ["/tmp", "/dev/shm"] {
        let dir = PathBuf::from(base).join(&suffix);
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let probe = dir.join(".dev-probe");
        let same_dev = fs::write(&probe, b"").is_ok()
            && fs::symlink_metadata(&dir)
                .and_then(|d| fs::symlink_metadata(&probe).map(|f| d.dev() == f.dev()))
                .unwrap_or(false);
        let _ = fs::remove_file(&probe);
        if same_dev {
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o1777)).unwrap();
            return dir;
        }
        let _ = fs::remove_dir_all(&dir);
    }
    panic!("no single-device temporary directory available");
}

fn subtree_fixture(label: &str) -> (PathBuf, PathBuf, PathBuf, File, Seen, u32) {
    let dir = single_dev_temp_dir(label);
    let root = dir.join("root");
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("data"), b"x").unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();

    let parent_fd = open_path(&dir, O_DIRECTORY).unwrap();
    let root_meta = fs::symlink_metadata(&root).unwrap();
    let root_seen = Seen::from_metadata(&root_meta);
    let my_uid = root_meta.uid();

    (dir, root, sub, parent_fd, root_seen, my_uid)
}

#[test]
fn verify_recursive_subtree_rejects_untrusted_writable_and_cross_device_entries() {
    let (dir, root, sub, parent_fd, root_seen, my_uid) = subtree_fixture("chown-dirs");

    if my_uid != 0 {
        let err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            &SubtreePolicy::production(),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("mutable or non-root directory"),
            "{err}"
        );
    }

    let owner_dir = |meta: &fs::Metadata| meta.uid() == my_uid && meta.mode() & 0o022 == 0;
    let owner_entry = |meta: &fs::Metadata| meta.uid() == my_uid;
    let base_policy = SubtreePolicy {
        is_trusted_dir: &owner_dir,
        is_trusted_entry: &owner_entry,
        child_dev: &MetadataExt::dev,
    };

    verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        &base_policy,
    )
    .unwrap();

    for mode in [0o775, 0o757, 0o1777] {
        fs::set_permissions(&sub, fs::Permissions::from_mode(mode)).unwrap();
        let err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            &base_policy,
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("mutable or non-root subtree"),
            "mode {mode:#o}: {err}"
        );
    }
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();

    // Cross-device regular file (e.g. file bind mount) and cross-device directory must both fail.
    let file_dev = |meta: &fs::Metadata| {
        if meta.is_file() {
            root_seen.dev.wrapping_add(1)
        } else {
            meta.dev()
        }
    };
    let file_dev_policy = SubtreePolicy {
        child_dev: &file_dev,
        ..base_policy
    };
    let file_dev_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        &file_dev_policy,
    )
    .unwrap_err();
    assert!(
        file_dev_err.to_string().contains("across mount points"),
        "{file_dev_err}"
    );

    let sub_ino = fs::symlink_metadata(&sub).unwrap().ino();
    let dir_dev = |meta: &fs::Metadata| {
        if meta.ino() == sub_ino {
            root_seen.dev.wrapping_add(1)
        } else {
            meta.dev()
        }
    };
    let dir_dev_policy = SubtreePolicy {
        child_dev: &dir_dev,
        ..base_policy
    };
    let dir_dev_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        &dir_dev_policy,
    )
    .unwrap_err();
    assert!(
        dir_dev_err.to_string().contains("across mount points"),
        "{dir_dev_err}"
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_recursive_subtree_rejects_symlinks_non_root_files_unreadable_and_swapped() {
    let (dir, root, sub, parent_fd, root_seen, my_uid) = subtree_fixture("chown-items");
    let owner_dir = |meta: &fs::Metadata| meta.uid() == my_uid && meta.mode() & 0o022 == 0;
    let owner_entry = |meta: &fs::Metadata| meta.uid() == my_uid;
    let base_policy = SubtreePolicy {
        is_trusted_dir: &owner_dir,
        is_trusted_entry: &owner_entry,
        child_dev: &MetadataExt::dev,
    };

    let link = sub.join("link");
    symlink("/etc/passwd", &link).unwrap();
    let link_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        root_seen,
        &base_policy,
    )
    .unwrap_err();
    assert!(
        link_err.to_string().contains("symbolic links"),
        "{link_err}"
    );
    fs::remove_file(&link).unwrap();

    if my_uid != 0 {
        let root_entry_policy = SubtreePolicy {
            is_trusted_entry: &|meta| meta.uid() == 0,
            ..base_policy
        };
        let file_err = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            &root_entry_policy,
        )
        .unwrap_err();
        assert!(
            file_err.to_string().contains("non-root subtree"),
            "{file_err}"
        );

        fs::set_permissions(&sub, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = verify_recursive_subtree_with(
            &root,
            &parent_fd,
            OsStr::new("root"),
            root_seen,
            &base_policy,
        );
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(unreadable.is_err());
    }

    let wrong_seen = Seen {
        ino: root_seen.ino.wrapping_add(1),
        ..root_seen
    };
    let swapped_err = verify_recursive_subtree_with(
        &root,
        &parent_fd,
        OsStr::new("root"),
        wrong_seen,
        &base_policy,
    )
    .unwrap_err();
    assert!(
        swapped_err
            .to_string()
            .contains("Changed during verification"),
        "{swapped_err}"
    );
    assert!(verified_elevated_chown_target(&root, true).is_err());

    fs::remove_dir_all(&dir).unwrap();
}
