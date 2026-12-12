use super::*;
use crate::fileops::{Engine, Notice, Stamp};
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
        "archiver".into(),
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
        echo replacement > "$4.new"
        mv "$4.new" "$4""#,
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
