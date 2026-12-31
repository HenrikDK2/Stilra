#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::{
    ffi::OsStrExt,
    fs::{PermissionsExt, symlink},
};
use stilra_os_files::file_tree::Stage;

fn fixture() -> (Stage, PathBuf) {
    let dir = Stage::with_prefix(Path::new("/tmp"), ".terminal-").unwrap();
    let path = dir.path().join(std::ffi::OsStr::from_bytes(
        b"-space ' \" # % ; $(foo)\n\xff",
    ));
    // Inert fixture for menu eligibility and command construction only.
    fs::write(&path, b"fixture").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    (dir, path)
}

#[test]
fn command_preserves_terminal_flags_and_exact_path_bytes() {
    let (_dir, path) = fixture();
    let identity = stamp(&path).unwrap();
    for (terminal, separator) in [
        ("/usr/bin/alacritty", "-e"),
        ("foot", "-e"),
        ("gnome-terminal", "--"),
        ("xfce4-terminal", "-x"),
        ("mate-terminal", "-x"),
        ("kitty", "--"),
    ] {
        let config = [terminal.into(), "--title".into(), "Example shell".into()];
        let mut launch = prepare(&config, &path, identity).unwrap();
        let command = launch.command_mut();
        assert_eq!(command.get_program(), terminal);
        assert!(command.get_current_dir().is_none());
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments.len(), 7);
        assert_eq!(arguments[0], "--title");
        assert_eq!(arguments[1], "Example shell");
        assert_eq!(arguments[2], separator);
        assert_eq!(arguments[3], env::current_exe().unwrap());
        assert_eq!(arguments[4], COMMAND);
        assert_eq!(arguments[5], key(identity).as_str());
        assert_eq!(
            file_uri::decode(arguments[6].to_str().unwrap()).unwrap(),
            path
        );
    }
    assert!(prepare(&[], &path, identity).is_err());
}

#[test]
fn configured_separators_and_subcommands_are_not_duplicated() {
    let (_dir, path) = fixture();
    for (config, expected) in [
        (vec!["foot", "-e"], vec!["-e"]),
        (vec!["gnome-terminal", "--"], vec!["--"]),
        (vec!["wezterm"], vec!["start", "--"]),
        (
            vec!["wezterm", "start", "--always-new-process"],
            vec!["start", "--always-new-process", "--"],
        ),
    ] {
        let config: Vec<_> = config.into_iter().map(String::from).collect();
        let mut launch = prepare(&config, &path, stamp(&path).unwrap()).unwrap();
        let args: Vec<_> = launch.command_mut().get_args().collect();
        assert_eq!(args.len(), expected.len() + 4);
        for (arg, value) in args.into_iter().zip(expected) {
            assert_eq!(arg, value);
        }
    }
}

#[test]
fn replaced_nonexecutable_and_linked_files_are_refused() {
    let (dir, path) = fixture();
    let expected = key(stamp(&path).unwrap());
    assert!(checked_file(&path, &expected).is_ok());
    fs::write(&path, b"changed fixture").unwrap();
    assert!(checked_file(&path, &expected).is_err());

    let alias = dir.path().join("link");
    symlink(&path, &alias).unwrap();
    assert!(stamp(&alias).is_none());
    assert!(stamp(dir.path()).is_none());
    let desktop = dir.path().join("tool.desktop");
    fs::rename(&path, &desktop).unwrap();
    assert!(stamp(&desktop).is_none());
    let app = dir.path().join("tool.AppImage");
    fs::rename(&desktop, &app).unwrap();
    assert!(stamp(&app).is_some());
    fs::set_permissions(&app, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(stamp(&app).is_none());
    assert_eq!(app.metadata().unwrap().mode() & 0o111, 0);
}

#[test]
fn helper_rejects_malformed_and_extra_arguments() {
    for argv in [
        vec![],
        vec!["id"],
        vec!["id", "smb://server/test"],
        vec!["id", "file:///local", "extra"],
    ] {
        assert!(run(argv.into_iter().map(OsString::from)).is_err());
    }
}
