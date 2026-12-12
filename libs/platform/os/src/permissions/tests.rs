use std::os::unix::fs::{PermissionsExt, symlink};

use super::trusted::is_trusted_mode;
use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/stilra-perm-{label}-{}-{}",
        std::process::id(),
        crate::random::hex(4).unwrap()
    ));
    fs::create_dir_all(&dir).unwrap();

    dir
}

fn fixture(code: i32) -> (PathBuf, PathBuf, PathBuf, Vec<(PathBuf, Seen)>) {
    let dir = temp_dir(&format!("code-{code}"));
    fs::create_dir_all(dir.join("tree/inner")).unwrap();
    fs::write(dir.join("tree/inner/file"), b"x").unwrap();
    fs::write(dir.join("-dash"), b"x").unwrap();
    let log = dir.join("log");
    let pkexec = dir.join("pkexec");
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n\
         if [ {code} = 0 ]; then exec \"$@\"; fi\nexit {code}\n",
        log.display()
    );
    fs::write(&pkexec, body).unwrap();
    fs::set_permissions(&pkexec, fs::Permissions::from_mode(0o755)).unwrap();
    let items = ["tree", "-dash"]
        .map(|name| {
            let path = dir.join(name);
            let seen = Seen::of(&path).unwrap();
            (path, seen)
        })
        .to_vec();

    (dir, pkexec, log, items)
}

#[test]
fn trusted_mode_rejects_sticky_world_and_group_writable_dirs() {
    assert!(is_trusted_mode(0, 0o40755));
    assert!(is_trusted_mode(0, 0o40555));
    assert!(is_trusted_mode(0, 0o100755));
    // Root-owned sticky world-writable (e.g. /tmp) and group-writable must fail.
    assert!(!is_trusted_mode(0, 0o41777));
    assert!(!is_trusted_mode(0, 0o41775));
    assert!(!is_trusted_mode(0, 0o40775));
    assert!(!is_trusted_mode(0, 0o40757));
    assert!(!is_trusted_mode(0, 0o40720));
    assert!(!is_trusted_mode(0, 0o40702));
    // Non-root owner must always fail.
    assert!(!is_trusted_mode(1000, 0o40755));
}

#[test]
fn verified_tool_accepts_safe_system_tools() {
    let rm = find_tool("rm").unwrap();
    let chown = find_tool("chown").unwrap();
    assert!(verified_tool(&rm).is_ok());
    assert!(verified_tool(&chown).is_ok());
}

#[test]
fn verified_tool_rejects_symlink_in_sticky_world_writable_dir() {
    let rm = find_tool("rm").unwrap();
    let link = PathBuf::from(format!(
        "/tmp/stilra-rm-link-{}-{}",
        std::process::id(),
        crate::random::hex(4).unwrap()
    ));
    symlink(&rm, &link).unwrap();
    let result = verified_tool(&link);
    fs::remove_file(&link).unwrap();
    assert!(result.is_err());
}

#[test]
fn verified_tool_rejects_user_owned_directory() {
    let dir = temp_dir("tool-user");
    let fake_rm = dir.join("rm");
    fs::write(&fake_rm, b"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&fake_rm, fs::Permissions::from_mode(0o755)).unwrap();
    let result = verified_tool(&fake_rm);
    fs::remove_dir_all(&dir).unwrap();
    assert!(result.is_err());
}

#[test]
fn dismissed_authentication_is_a_cancel() {
    let (dir, pkexec, _, items) = fixture(126);
    let targets: Vec<_> = items.iter().map(|(path, _)| path.clone()).collect();
    let error = invoke_remove(pkexec.as_os_str(), Path::new("/bin/rm"), &targets).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(dir.join("tree").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_authentication_is_an_error() {
    let (dir, pkexec, _, items) = fixture(127);
    let targets: Vec<_> = items.iter().map(|(path, _)| path.clone()).collect();
    let error = invoke_remove(pkexec.as_os_str(), Path::new("/bin/rm"), &targets).unwrap_err();
    assert_ne!(error.kind(), io::ErrorKind::Interrupted);
    assert!(dir.join("tree").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_sticky_world_writable_and_user_owned_ancestors() {
    let (dir, pkexec, log, items) = fixture(0);
    let error = remove_through(pkexec.as_os_str(), &items).unwrap_err();
    assert!(
        error.to_string().contains("mutable or non-root ancestor"),
        "{error}"
    );

    // Direct child of /tmp (root-owned sticky world-writable 0o1777) must also be rejected.
    let direct_tmp = PathBuf::from(format!(
        "/tmp/stilra-direct-{}-{}",
        std::process::id(),
        crate::random::hex(4).unwrap()
    ));
    fs::write(&direct_tmp, b"x").unwrap();
    let seen = Seen::of(&direct_tmp).unwrap();
    let direct_err = remove_through(pkexec.as_os_str(), &[(direct_tmp.clone(), seen)]).unwrap_err();
    assert!(
        direct_err
            .to_string()
            .contains("mutable or non-root ancestor"),
        "{direct_err}"
    );
    fs::remove_file(&direct_tmp).unwrap();

    assert!(!log.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_symlink_parent_swap_and_unsafe_paths() {
    let (dir, pkexec, log, _) = fixture(0);
    let real_parent = dir.join("real");
    fs::create_dir_all(&real_parent).unwrap();
    let target = real_parent.join("victim");
    fs::write(&target, b"x").unwrap();
    let seen = Seen::of(&target).unwrap();

    let link_parent = dir.join("swapped");
    symlink(&real_parent, &link_parent).unwrap();
    let swapped_path = link_parent.join("victim");
    assert!(remove_through(pkexec.as_os_str(), &[(swapped_path, seen)]).is_err());

    for path in ["/", "/proc", "relative/path", "/tmp/../etc/passwd"] {
        let path = PathBuf::from(path);
        assert!(remove_through(pkexec.as_os_str(), &[(path, seen)]).is_err());
    }

    assert!(!log.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn verified_tool_rejects_mutable_parent_alias_to_a_trusted_directory() {
    let dir = temp_dir("tool-parent");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
    let rm = find_tool("rm").unwrap();
    let alias = dir.join("bin");
    symlink(rm.parent().unwrap(), &alias).unwrap();
    let real = verified_tool(&rm);
    let redirected = verified_tool(&alias.join("rm"));
    fs::remove_dir_all(&dir).unwrap();
    assert!(real.is_ok());
    assert!(redirected.is_err());
}

#[test]
fn elevated_target_rejects_mutable_relative_and_symlink_ancestors() {
    let dir = temp_dir("chown-target");
    let real_parent = dir.join("real");
    fs::create_dir_all(&real_parent).unwrap();
    let file = real_parent.join("file");
    fs::write(&file, b"x").unwrap();
    let link_parent = dir.join("link");
    symlink(&real_parent, &link_parent).unwrap();

    for path in [
        file.as_path(),
        &link_parent.join("file"),
        Path::new("relative/file"),
        Path::new("/tmp/../etc/passwd"),
        Path::new("/"),
    ] {
        assert!(verified_elevated_target(path, "untrusted").is_err());
    }

    fs::remove_dir_all(&dir).unwrap();
}
