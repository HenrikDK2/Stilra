#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{Engine, Notice, Stamp};
use std::path::Path;

/// A successful process can still omit a member or replace the archive during extraction.
fn fixture(script: &str) -> (Stage, PathBuf, Job) {
    let dir = Stage::with_prefix(Path::new("/tmp"), ".extract-test-").unwrap();
    let source = dir.path().join("input.zip");
    fs::write(&source, b"PK\x03\x04original").unwrap();
    let command = vec![
        "/bin/sh".into(),
        "-c".into(),
        format!(
            r#"
            if [ "$1" = -tvf ]; then
                echo '-rw-r--r-- 1 user group 4 Jan 01 2026 first'
                echo '-rw-r--r-- 1 user group 4 Jan 01 2026 second'
            else
                echo one > "$6/first"
                {script}
            fi
        "#
        ),
        source.to_string_lossy().into_owned(),
    ];
    let stamp = Stamp::from(&source.symlink_metadata().unwrap());
    let job = Job::extract_and_trash(source.clone(), command, HereMode::Flat, stamp);
    (dir, source, job)
}

#[test]
fn missing_short_or_unsafe_members_keep_the_archive() {
    for script in [
        "true",
        r#"echo x > "$6/second""#,
        r#"ln -s /tmp "$6/second""#,
    ] {
        let (dir, source, job) = fixture(script);
        let (_, notice) = Engine::default().run(job);
        assert!(matches!(notice, Notice::Done(_)));
        assert_eq!(fs::read(dir.path().join("first")).unwrap(), b"one\n");
        assert!(source.exists());
    }
}

#[test]
fn replaced_archive_survives_successful_extraction() {
    let (_dir, source, job) = fixture(
        r#"echo two > "$6/second"
        echo replacement > "$0.new"
        mv "$0.new" "$0""#,
    );
    let (_, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Done("error")));
    assert_eq!(fs::read(source).unwrap(), b"replacement\n");
}

#[test]
fn interrupted_or_skipped_conflicts_preserve_the_archive() {
    for answer in [Answer::Cancel, Answer::Skip] {
        let (dir, source, job) = fixture(r#"echo two > "$6/second""#);
        let conflict = dir.path().join("second");
        fs::write(&conflict, b"old").unwrap();
        let mut engine = Engine::default();
        let (mut job, notice) = engine.run(job);
        assert!(matches!(notice, Notice::Conflict(_)));
        job.answer(answer, Some(false));
        let (_, notice) = engine.run(job);
        assert!(matches!(notice, Notice::Done(_)));
        assert_eq!(fs::read(conflict).unwrap(), b"old");
        assert!(source.exists());
    }
}

#[test]
fn unknown_rar_sizes_require_consent_after_either_failure() {
    use std::{env, process::Command};
    if env::var_os("ISOLATED_RAR_HELPER").is_none() {
        let root = Stage::with_prefix(&env::temp_dir(), ".rar-fixture-").unwrap();
        let fallback = root.path().join("unrar");
        fs::write(
            &fallback,
            r#"#!/bin/sh
case "$1" in
    lb) echo item ;;
    x) echo written > "$7/item" ;;
    *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&fallback, Permissions::from_mode(0o700)).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("ISOLATED_RAR_HELPER", "1")
            .env("PATH", root.path())
            .env("TMPDIR", root.path())
            .arg("unknown_rar_sizes_require_consent_after_either_failure")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    for list in [
        "exit 1",
        "echo '-rw------- 1 user group 8 Jan 01 2026 item'",
    ] {
        for answer in [Answer::Cancel, Answer::Proceed] {
            let dir = Stage::with_prefix(&env::temp_dir(), ".rar-test-").unwrap();
            let source = dir.path().join("input.rar");
            fs::write(&source, b"Rar!\x1a\x07\0").unwrap();
            let command = vec![
                "/bin/sh".into(),
                "-c".into(),
                format!(
                    r#"if [ "$1" = -tvf ]; then {list}; else echo partial > "$6/partial"; exit 1; fi"#
                ),
                "archiver".into(),
            ];
            let stamp = Stamp::from(&source.symlink_metadata().unwrap());
            let job = Job::extract(source, command, Placement::Here(HereMode::Flat), stamp);
            let mut engine = Engine::default();
            let (mut job, notice) = engine.run(job);
            assert!(
                matches!(notice, Notice::ConfirmExtract),
                "primary listing: {list}"
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            job.answer(answer, None);
            let (_, notice) = engine.run(job);
            if answer == Answer::Cancel {
                assert!(matches!(notice, Notice::Done("cancel")));
                assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            } else {
                assert!(matches!(notice, Notice::Done("ok")));
                assert_eq!(fs::read(dir.path().join("item")).unwrap(), b"written\n");
                assert!(!dir.path().join("partial").exists());
            }
        }
    }
}

#[test]
fn replacing_a_listed_archive_cannot_change_extracted_bytes_or_trash_the_replacement() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".stable-source-").unwrap();
    let source = dir.path().join("input.zip");
    let original = b"PK\x03\x04original";
    fs::write(&source, original).unwrap();
    let stamp = Stamp::from(&source.symlink_metadata().unwrap());
    // The test gives the helper the visible path independently of the archive
    // input so it can simulate a rename between listing and extraction.
    let command = vec![
        "/bin/sh".into(),
        "-c".into(),
        r#"
          if [ "$1" = -tvf ]; then
              echo '-rw-r--r-- 1 user group 12 Jan 01 2026 item'
              echo replacement > "$0.new"
              mv "$0.new" "$0"
          else
              cat "$4" > "$6/item"
          fi
        "#
        .into(),
        source.to_string_lossy().into_owned(),
    ];
    let job = Job::extract_and_trash(source.clone(), command, HereMode::Flat, stamp);
    let (_, notice) = Engine::default().run(job);
    assert_eq!(fs::read(dir.path().join("item")).unwrap(), original);
    assert!(matches!(notice, Notice::Done("error")));
    assert_eq!(fs::read(source).unwrap(), b"replacement\n");
}

#[test]
fn queued_extract_refuses_a_replacement_before_launching_the_archiver() {
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".queued-source-").unwrap();
    let source = dir.path().join("input.zip");
    fs::write(&source, b"PK\x03\x04original").unwrap();
    let stamp = Stamp::from(&source.symlink_metadata().unwrap());
    let marker = dir.path().join("started");
    let command = vec![
        "/bin/sh".into(),
        "-c".into(),
        r#"echo started > "$0""#.into(),
        marker.to_string_lossy().into_owned(),
    ];
    let job = Job::extract(
        source.clone(),
        command,
        Placement::Here(HereMode::Flat),
        stamp,
    );
    let replacement = dir.path().join("new");
    fs::write(&replacement, b"PK\x03\x04other").unwrap();
    fs::rename(replacement, &source).unwrap();
    let (_, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Error(_)));
    assert!(!marker.exists());
    assert_eq!(fs::read(source).unwrap(), b"PK\x03\x04other");
}

#[test]
fn read_only_top_folder_is_extracted_with_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let (dir, _source, job) =
        fixture(r#"mkdir "$6/item"; echo text > "$6/item/file"; chmod 555 "$6/item""#);
    let (_, notice) = Engine::default().run(job);
    assert!(matches!(notice, Notice::Done(_)));
    let folder = dir.path().join("item");
    assert_eq!(fs::read(folder.join("file")).unwrap(), b"text\n");
    assert_eq!(
        folder.metadata().unwrap().permissions().mode() & 0o777,
        0o555
    );
}
