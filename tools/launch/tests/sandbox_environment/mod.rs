//! Cargo homes and profile output retain their private layout and bounded error handling.

use super::*;

mod prefetch;
mod support;

use support::Sandbox;

#[test]
fn script_shells_are_read_only_and_independent_of_the_login_shell() {
    let mut user = host::user();

    for login in ["/bin/bash", "/bin/sh", "/nix/store/test/bin/fish"] {
        user.shell = login.into();
        let mut args = Args::default();
        assert_eq!(shell_bind(&mut args, &user).unwrap(), login);
        let mut expected = Args::default();

        for path in ["/bin/sh", "/bin/bash"] {
            expected.bind("--ro-bind", nix_binary(path, "bash").unwrap(), path);
        }

        assert_eq!(args.0, expected.0);
    }
}

#[test]
fn vulkan_tests_find_the_loader_setting_they_need() {
    let user = host::user();
    let clean = environment(
        &user,
        "/run",
        "/bin/sh",
        Path::new("/cargo"),
        Path::new("/target"),
    );
    let layers = ("VK_LOADER_LAYERS_DISABLE".to_string(), "*".to_string());

    assert!(clean.contains(&layers));
}

#[test]
fn cargo_home_resolves_a_new_relative_directory() {
    let sandbox = Sandbox::new();
    let expected = sandbox.repo.join("new cargo");
    let mut command = sandbox.registry_command(&expected);
    command.env("CARGO_HOME", "new cargo");
    sandbox.run(command);
    sandbox.assert_fetch_home(&expected);
}

#[test]
fn cargo_home_resolves_a_new_child_beneath_a_symlinked_parent() {
    let sandbox = Sandbox::new();
    let parent = sandbox.root.join("real-parent");
    let alias = sandbox.root.join("parent-alias");
    fs::create_dir(&parent).unwrap();
    std::os::unix::fs::symlink(&parent, &alias).unwrap();
    let prepared = alias.join("new-cargo");
    let expected = parent.join("new-cargo");
    let mut command = sandbox.registry_command(&expected);
    command
        .env("CARGO_HOME", &prepared)
        .env("SANDBOX_PREPARE_CARGO_HOME", &prepared);
    sandbox.run(command);
    sandbox.assert_fetch_home(&prepared);
    assert_eq!(fs::canonicalize(prepared).unwrap(), expected);
}

#[test]
fn cargo_home_uses_inherited_home_without_cargo_override() {
    let sandbox = Sandbox::new();
    let home = sandbox.root.join("inherited-home");
    let expected = home.join(".cargo");
    let mut command = sandbox.registry_command(&expected);
    command.env("HOME", &home);
    sandbox.run(command);
    sandbox.assert_fetch_home(&expected);
}

#[test]
fn cargo_home_ignores_an_empty_cargo_override() {
    let sandbox = Sandbox::new();
    let home = sandbox.root.join("inherited-home");
    let expected = home.join(".cargo");
    let mut command = sandbox.registry_command(&expected);
    command.env("HOME", &home).env("CARGO_HOME", "");
    sandbox.run(command);
    sandbox.assert_fetch_home(&expected);
}

#[test]
fn cargo_home_falls_back_to_passwd_without_home() {
    let sandbox = Sandbox::new();
    let expected = sandbox.passwd_home.join(".cargo");
    sandbox.run(sandbox.registry_command(&expected));
    sandbox.assert_fetch_home(&expected);
}

#[test]
fn cargo_home_falls_back_to_passwd_for_empty_home() {
    let sandbox = Sandbox::new();
    let expected = sandbox.passwd_home.join(".cargo");
    let mut command = sandbox.registry_command(&expected);
    command.env("HOME", "");
    sandbox.run(command);
    sandbox.assert_fetch_home(&expected);
}

#[test]
fn cargo_home_override_wins_and_follows_existing_symlinks() {
    let sandbox = Sandbox::new();
    let expected = sandbox.root.join("real-cargo");
    let alias = sandbox.root.join("cargo-alias");
    fs::create_dir(&expected).unwrap();
    std::os::unix::fs::symlink(&expected, &alias).unwrap();
    let mut command = sandbox.registry_command(&expected);
    command
        .env("HOME", sandbox.root.join("other-home"))
        .env("CARGO_HOME", alias);
    sandbox.run(command);
    sandbox.assert_fetch_home(&expected);
}

#[test]
#[ignore = "subprocess fixture"]
fn registry_child() {
    let root = PathBuf::from(std::env::var_os("SANDBOX_TEST_ROOT").unwrap());
    let expected = PathBuf::from(std::env::var_os("SANDBOX_EXPECTED_CARGO_HOME").unwrap());
    let mut args = Args::default();
    let (cargo, mounts) = cargo_registry(&mut args, &root.join("passwd-home"), &root.join("repo"))
        .expect("registry preparation");
    assert_eq!(cargo, expected);
    let user = User {
        uid: 1000,
        name: "sandbox-user".into(),
        home: root.join("passwd-home"),
        shell: "/bin/sh".into(),
    };
    let target = root.join("repo/.target");
    let clean = environment(&user, "/run/user/1000", "/bin/sh", &cargo, &target);
    assert!(clean.contains(&("CARGO_TARGET_DIR".into(), target.display().to_string())));
    assert!(clean.contains(&("CARGO_HOME".into(), expected.display().to_string())));
    let expected_mounts: Vec<PathBuf> = ["src", "cache", "index"]
        .map(|component| expected.join("registry").join(component))
        .into();
    assert_eq!(mounts, expected_mounts);
    let expected_args: Vec<OsString> = expected_mounts
        .iter()
        .flat_map(|path| [OsString::from("--ro-bind"), path.into(), path.into()])
        .collect();
    assert_eq!(args.0, expected_args);
}

#[test]
fn profile_output_retries_an_existing_directory_name() {
    let sandbox = Sandbox::new();
    let occupied = sandbox.root.join("sandbox-a0");
    fs::create_dir(&occupied).unwrap();
    let created = profile_output_dir(sandbox.root.path(), 10).unwrap();
    assert_eq!(created, sandbox.root.join("sandbox-a1"));
    assert!(occupied.is_dir());
}

#[test]
fn profile_output_keeps_private_permissions_and_mounts() {
    let sandbox = Sandbox::new();
    let mut command = sandbox.command("profile_child");
    command.env("WM_PROFILE", sandbox.root.join("profiles"));
    sandbox.run(command);
}

#[test]
fn profile_output_reports_permanent_errors_promptly() {
    let sandbox = Sandbox::new();
    let invalid = sandbox.root.join("profile-file");
    fs::write(&invalid, "keep this file").unwrap();
    let mut command = sandbox.command("profile_error_child");
    command.env("WM_PROFILE", &invalid);
    sandbox.run(command);
    assert_eq!(fs::read_to_string(invalid).unwrap(), "keep this file");
}

#[test]
#[ignore = "subprocess fixture"]
fn profile_child() {
    use std::os::unix::fs::PermissionsExt;
    let destination = PathBuf::from(std::env::var_os("WM_PROFILE").unwrap());
    let mut created = Vec::new();

    for _ in 0..2 {
        let mut args = Args::default();
        let mut clean = Vec::new();
        make_profile_dir(&mut args, &mut clean).unwrap();
        assert_eq!(args.0.len(), 3);
        assert_eq!(args.0[0], "--bind");
        assert_eq!(args.0[2], "/profile");
        let output = PathBuf::from(&args.0[1]);
        assert_eq!(output.parent(), Some(destination.as_path()));
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            clean,
            [
                ("WM_PROFILE".into(), "/profile".into()),
                ("STILRA_PROFILE".into(), "1".into())
            ]
        );
        created.push(output);
    }

    assert_ne!(created[0], created[1]);
}

#[test]
#[ignore = "subprocess fixture"]
fn profile_error_child() {
    let root = PathBuf::from(std::env::var_os("SANDBOX_TEST_ROOT").unwrap());
    let missing = root.join("missing-parent");
    let error = profile_output_dir(&missing, 0).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let destination = std::env::var("WM_PROFILE").unwrap();
    let mut args = Args::default();
    let mut clean = Vec::new();
    let error = make_profile_dir(&mut args, &mut clean).unwrap_err();
    assert!(error.starts_with(&format!("profile output {destination}: ")));
    assert!(args.0.is_empty());
    assert!(clean.is_empty());
}

/// Host and sandbox builds share units, and binaries carry paths that exist on both sides, only
/// when the checkout has one path.
#[test]
fn the_checkout_keeps_its_host_path() {
    let words = |repo: &str| {
        let mut args = Args::default();
        let repo = Path::new(repo);
        mount_checkout(&mut args, repo, &repo.join(".target"));
        args.0
            .join(std::ffi::OsStr::new(" "))
            .into_string()
            .unwrap()
    };
    assert_eq!(
        words("/home/me/stilra"),
        "--ro-bind /home/me/stilra /home/me/stilra \
         --bind /home/me/stilra/.target /home/me/stilra/.target --chdir /home/me/stilra"
    );
    // The alias is mounted already.
    assert_eq!(words("/workspace"), "--chdir /workspace");
}

#[test]
fn the_nix_build_group_has_the_id_the_namespace_reports() {
    let host = "root:x:0:\nnixbld:x:30000:nixbld1,nixbld2\nusers:x:100:me\n";
    assert_eq!(
        sandbox_groups(host),
        "root:x:0:\nnixbld:x:65534:nixbld1,nixbld2\nusers:x:100:me\n"
    );
}
