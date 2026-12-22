//! Named outputs share the ordinary configuration editor and managed write path.
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};
use stilra_config::{edit_outputs, read_to_string};
use stilra_test::Sandbox;

#[test]
fn commented_braces_and_quoted_names_keep_edits_within_one_output() {
    let dir = Sandbox::new("config-outputs");
    let path = dir.join("config");
    let before = "output \"DP-1\" { # monitor\r\n  scale = 2\r\n} # monitor\r\noutput DP-2 {\r\n  hdr = no # untouched\r\n}\r\n";
    fs::write(&path, before).unwrap();
    assert!(edit_outputs(&path, "hdr", &[("DP-1", "yes")]).unwrap());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        before.replace("} # monitor", "    hdr = yes\r\n} # monitor")
    );
    assert!(!edit_outputs(&path, "hdr", &[("DP-1", "yes")]).unwrap());
}

#[test]
fn a_monitor_named_by_make_model_and_serial_is_edited_in_place_or_added() {
    let dir = Sandbox::new("config-outputs");
    let path = dir.join("config");
    let before = "output \"ACM Wide 27 42\" {\n    hdr = no\n}\n";
    fs::write(&path, before).unwrap();
    let changes = [("ACM Wide 27 42", "yes"), ("ACM Wide 27 43", "auto")];
    assert!(edit_outputs(&path, "hdr", &changes).unwrap());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "{}output \"ACM Wide 27 43\" {{\n    hdr = auto\n}}\n",
            before.replace("no", "yes")
        )
    );

    for name in ["DP-1 {", "a\"b", "a b\" {", "a\nb", " ", "a = b"] {
        assert!(edit_outputs(&path, "hdr", &[(name, "yes")]).is_err());
    }
}

#[test]
fn invalid_second_output_does_not_publish_partial_changes() {
    let dir = Sandbox::new("config-outputs");
    let path = dir.join("config");
    let before = "output DP-1 { }\noutput DP-2 {\n";
    fs::write(&path, before).unwrap();
    assert!(edit_outputs(&path, "hdr", &[("DP-1", "yes"), ("DP-2", "auto")]).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn system_and_managed_writeback() {
    if let Some(home) = std::env::var_os("STILRA_TEST_OUTPUT_HOME") {
        let home = Path::new(&home);
        let system = home.join("system");
        let text = "output DP-1 {\n    scale = 2\n    hdr = no\n}\n";
        fs::write(&system, text).unwrap();
        edit_outputs(&system, "hdr", &[("DP-1", "auto")]).unwrap();
        assert_eq!(fs::read_to_string(&system).unwrap(), text);
        assert_eq!(read_to_string(&system).unwrap(), text.replace("no", "auto"));
        let managed = home.join("stilra/config.managed");
        symlink(&system, &managed).unwrap();
        edit_outputs(&managed, "hdr", &[("DP-1", "yes")]).unwrap();
        assert!(managed.is_symlink());
        assert_eq!(fs::read_to_string(&system).unwrap(), text);
        assert_eq!(
            fs::read_to_string(home.join("stilra/config.local")).unwrap(),
            "output DP-1 {\n    hdr = yes\n}\n"
        );
        assert_eq!(read_to_string(&managed).unwrap(), text.replace("no", "yes"));
        return;
    }
    let dir = Sandbox::new("config-outputs");
    let home = dir.create_dir("xdg");
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "system_and_managed_writeback"])
        .env("STILRA_TEST_OUTPUT_HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .env("STILRA_DEFAULT_CONFIG", home.join("system"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}
