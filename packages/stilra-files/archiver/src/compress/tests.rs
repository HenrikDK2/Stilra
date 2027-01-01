#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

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

/// The verified bsdtar, or the one on `PATH` where no tool can be verified: in the sandbox of anyone
/// but root, the tools of root belong to nobody.
fn encryptor() -> io::Result<Command> {
    encrypted::command().or_else(|error| {
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "{error}");
        let path = std::env::var_os("PATH").unwrap();
        let tool = std::env::split_paths(&path)
            .map(|dir| dir.join("bsdtar"))
            .find(|tool| tool.is_file())
            .unwrap();
        let mut command = Command::new(tool);
        command.env_clear().env("LC_ALL", "C");
        Ok(command)
    })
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
fn nested_members_keep_native_components_and_reject_invalid_paths() {
    let root = Path::new("/work");
    let mut request = request(root, "secret");
    let nested = Path::new(OsStr::from_bytes(b"nested/-file\xff"));
    request.sources = vec![root.join(nested)];
    assert_eq!(request.members().unwrap(), [Path::new(".").join(nested)]);

    for path in [
        root.to_owned(),
        root.join("nested/../../outside"),
        root.join("nested/nul\0name"),
        PathBuf::from("/work-other/file"),
    ] {
        request.sources = vec![path];
        assert_eq!(
            request.members().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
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
    request.run_with(&Progress::default(), encryptor).unwrap();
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

#[test]
fn free_name_among_resolves_clashes_in_memory() {
    use std::collections::HashSet;

    assert_eq!(
        free_name_among("Archive", ArchiveFormat::Zip, |_| false),
        "Archive.zip"
    );

    let mut taken = HashSet::new();
    taken.insert("Archive.zip".to_owned());
    for n in 2..=500 {
        taken.insert(format!("Archive ({n}).zip"));
    }
    assert_eq!(
        free_name_among("Archive", ArchiveFormat::Zip, |name| taken.contains(name)),
        "Archive (501).zip"
    );
}

#[test]
fn measure_sources_sums_files_and_caps_huge_trees() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-measure-").unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("a.bin"), [0u8; 12]).unwrap();
    fs::write(root.join("sub/b.bin"), [0u8; 30]).unwrap();
    assert_eq!(
        measure_sources(&[root.join("a.bin"), root.join("sub")]),
        Some(42)
    );

    let big = root.join("big");
    fs::create_dir(&big).unwrap();
    for i in 0..5005 {
        fs::write(big.join(format!("f{i}")), b"").unwrap();
    }
    assert_eq!(measure_sources(&[big]), None);
}
