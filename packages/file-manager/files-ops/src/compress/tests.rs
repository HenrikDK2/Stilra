use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

use stilra_sys::{inherit, secret::SecretInput};

use super::*;

fn unlock(path: &Path, password: &str) -> std::process::Output {
    let mut command = Command::new("bsdtar");
    command.env("LC_ALL", "C");
    inherit::new_session(&mut command);
    let mut child = command
        .arg("-xOf")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = writeln!(child.stdin.take().unwrap(), "{password}");
    // bsdtar can keep prompting on EOF after a bad password. Stop the
    // test child after repeated prompts rather than waiting for its retry limit.
    let mut prompts = [0; 128];
    if child
        .stderr
        .take()
        .unwrap()
        .read_exact(&mut prompts)
        .is_ok()
    {
        let _ = child.kill();
    }
    child.wait_with_output().unwrap()
}

fn request(root: &Path, value: &str) -> Compression {
    let mut password = SecretInput::new(1024);
    assert!(password.replace(0..0, value));
    Compression {
        sources: vec![root.join("folder")],
        parent: root.to_owned(),
        destination: root.to_owned(),
        name: "protected".into(),
        format: ArchiveFormat::Zip,
        levels: Levels::default(),
        archiver: vec!["bsdtar".into()],
        config: root.join("settings"),
        password: Some(password),
    }
}

#[test]
fn encrypted_zip_requires_the_matching_password() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-zip-").unwrap();
    let root = dir.path();
    fs::create_dir(root.join("folder")).unwrap();
    fs::write(root.join("folder/first"), "private").unwrap();
    fs::write(root.join("folder/second"), "private").unwrap();
    fs::write(root.join("folder/empty"), "").unwrap();
    fs::write(root.join("protected.zip"), "existing").unwrap();
    fs::write(root.join("settings"), "").unwrap();

    let boundary = format!("{}abc", "ü".repeat(126));
    let value = boundary.as_str();
    let request = request(root, value);
    request.run(&Progress::default()).unwrap();
    let path = root.join("protected (2).zip");
    assert_eq!(fs::read(root.join("protected.zip")).unwrap(), b"existing");
    assert!(!fs::read_to_string(&request.config).unwrap().contains(value));
    let wrong = unlock(&path, &value[..value.len() - 1]);
    assert!(!wrong.status.success());
    assert!(wrong.stdout.is_empty());
    let right = unlock(&path, value);
    assert!(right.status.success());
    assert_eq!(right.stdout, b"privateprivate");
}

#[test]
fn unsafe_encryption_requests_never_publish_plain_archives() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-zip-").unwrap();
    let root = dir.path();
    fs::create_dir(root.join("folder")).unwrap();
    fs::write(root.join("folder/first"), "private").unwrap();
    for value in ["", &"x".repeat(1024), &"ü".repeat(128)] {
        assert!(request(root, value).run(&Progress::default()).is_err());
    }
    let mut invalid = request(root, "password");
    invalid.format = ArchiveFormat::Gzip;
    assert!(invalid.run(&Progress::default()).is_err());
    std::os::unix::fs::symlink("first", root.join("folder/link")).unwrap();
    assert!(request(root, "password").run(&Progress::default()).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn rejects_plain_zip_even_if_writer_reports_success() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-zip-").unwrap();
    let root = dir.path();
    fs::create_dir(root.join("folder")).unwrap();
    fs::write(root.join("folder/first"), "private").unwrap();
    let mut plain = request(root, "");
    plain.password = None;
    plain.run(&Progress::default()).unwrap();
    assert!(encrypted::verify(&root.join("protected.zip"), &Progress::default()).is_err());
}

#[test]
fn encryption_never_launches_the_path_helper() {
    use std::{env, os::unix::fs::PermissionsExt};

    if env::var_os("ISOLATED_ZIP_PATH").is_none() {
        let dir = Stage::with_prefix(&env::temp_dir(), ".private-zip-").unwrap();
        let path = dir.path();
        let helper = path.join("bsdtar");
        fs::write(&helper, "#!/bin/sh\necho invoked > \"$0.used\"\nexit 1\n").unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir(path.join("folder")).unwrap();
        fs::write(path.join("folder/input"), "fixture").unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("ISOLATED_ZIP_PATH", path)
            .env("PATH", path)
            .env("STILRA_ZIP_BSDTAR", &helper)
            .arg("encryption_never_launches_the_path_helper")
            .status()
            .unwrap();
        assert!(status.success());
        assert!(!path.join("bsdtar.used").exists());
        return;
    }
    let dir = PathBuf::from(env::var_os("ISOLATED_ZIP_PATH").unwrap());
    let result = request(&dir, "fixture").run(&Progress::default());
    if result.is_err() {
        assert!(!dir.join("protected.zip").exists());
    }
}
