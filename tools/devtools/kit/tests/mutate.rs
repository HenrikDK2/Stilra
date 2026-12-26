use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::process::Command;

#[test]
fn an_already_failing_control_never_kills_a_mutation() {
    let dir = std::env::temp_dir().join(format!("kit-control-{}", std::process::id()));
    fs::create_dir_all(dir.join("tools/scripts/dev")).unwrap();
    fs::write(dir.join(".gitignore"), "target/\n").unwrap();
    let source = dir.join("input.rs");
    fs::write(&source, "let value = 5;\n").unwrap();
    let sandbox = dir.join("tools/scripts/dev/sandbox");
    fs::write(&sandbox, "#!/bin/sh\ncat input.rs\nexit 100\n").unwrap();
    fs::set_permissions(&sandbox, fs::Permissions::from_mode(0o755)).unwrap();
    let init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap();
    assert!(init.success());

    let out = Command::new(env!("CARGO_BIN_EXE_kit"))
        .args(["mutate", "input.rs:1", "5", "6", "--", "-p", "example"])
        .env("KIT_ROOT", &dir)
        .env_remove("KIT_REPORT")
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("unmutated control exited 100"));
    assert_eq!(
        fs::read_to_string(dir.join("target/kit/mutate-control.log")).unwrap(),
        "let value = 5;\n"
    );
    assert!(!dir.join("target/kit/mutate.log").exists());
    assert_eq!(fs::read_to_string(&source).unwrap(), "let value = 5;\n");
    fs::remove_dir_all(dir).unwrap();
}
