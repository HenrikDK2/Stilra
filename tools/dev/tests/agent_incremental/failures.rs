//! Reuse cannot bypass source validation or acknowledge failed delivery.

use super::{
    RECEIPT, SESSION, assert_failed_without_update, context, continued, field, fixture, receipt,
    recorded, sources,
};
use std::io::Read;
use std::os::unix::fs::symlink;
use std::process::{Command, Stdio};

#[test]
fn known_required_sources_are_revalidated_before_any_mode_emits_output() {
    for damage in [
        "missing",
        "empty",
        "blank",
        "invalid-utf8",
        "outside-symlink",
    ] {
        let repo = fixture();
        recorded(&repo, &["--area", "general"]);
        let before = receipt(&repo);
        let guide = "docs/development/architecture.md";
        let path = repo.dir.join(guide);
        std::fs::remove_file(&path).unwrap();

        match damage {
            "missing" => {}
            "empty" => std::fs::write(&path, []).unwrap(),
            "blank" => std::fs::write(&path, " \t\n").unwrap(),
            "invalid-utf8" => std::fs::write(&path, [0xff, 0xfe]).unwrap(),
            "outside-symlink" => {
                let outside = repo.dir.parent().unwrap().join("outside-guidance.md");
                std::fs::write(&outside, "PRIVATE_OUTSIDE_GUIDANCE").unwrap();
                symlink(outside, &path).unwrap();
            }
            _ => unreachable!(),
        }

        let run = continued(&repo, &["--area", "general"]);
        assert_failed_without_update(&repo, &run, &before);
        assert!(run.stderr.contains(guide), "{damage}: {}", run.stderr);

        for mode in ["--list", "--explain"] {
            let run = context(
                &repo,
                &[
                    "worker",
                    "--session",
                    SESSION,
                    "--since",
                    RECEIPT,
                    mode,
                    "--area",
                    "general",
                ],
            );
            assert_failed_without_update(&repo, &run, &before);
            assert!(run.stderr.contains(guide), "{damage}: {}", run.stderr);
        }
    }
}

#[test]
fn off_scope_missing_guidance_is_retained_and_checked_when_required_again() {
    let repo = fixture();
    recorded(&repo, &["--area", "ui"]);
    let guide = "docs/development/design.md";
    let body = std::fs::read_to_string(repo.dir.join(guide)).unwrap();
    let known = field(&receipt(&repo), guide).to_string();
    std::fs::remove_file(repo.dir.join(guide)).unwrap();
    let narrowed = continued(&repo, &["--area", "general"]);
    assert_eq!(narrowed.code, 0, "{}", narrowed.stderr);
    assert!(sources(&narrowed.stdout).is_empty());
    assert_eq!(field(&receipt(&repo), guide), known);
    let before = receipt(&repo);
    let expanded = continued(&repo, &["--area", "ui"]);
    assert_failed_without_update(&repo, &expanded, &before);
    assert!(expanded.stderr.contains(guide));
    repo.write(guide, &body);
    let restored = continued(&repo, &["--area", "ui"]);
    assert_eq!(restored.code, 0, "{}", restored.stderr);
    assert!(sources(&restored.stdout).is_empty());
}

#[test]
fn a_newly_required_missing_document_prevents_emission_and_state_updates() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    std::fs::remove_file(repo.dir.join("docs/development/design.md")).unwrap();
    let run = continued(&repo, &["--area", "ui"]);
    assert_failed_without_update(&repo, &run, &before);
    assert!(run.stderr.contains("docs/development/design.md"));
}

#[test]
fn failed_stdout_cannot_create_or_advance_a_receipt() {
    for has_receipt in [false, true] {
        let repo = fixture();

        if has_receipt {
            recorded(&repo, &["--area", "general"]);
        }

        let before = std::fs::read(repo.dir.join(RECEIPT)).ok();
        repo.write(
            "docs/vision.md",
            "# New guidance pending successful delivery\n",
        );
        let mut args = vec![
            "agent-context",
            "worker",
            "--session",
            SESSION,
            "--manifest",
            RECEIPT,
            "--area",
            "general",
        ];

        if has_receipt {
            args.extend_from_slice(&["--since", RECEIPT]);
        }

        let sink = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .args(args)
            .current_dir(&repo.dir)
            .stdout(Stdio::from(sink))
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!output.stderr.is_empty());
        assert_eq!(std::fs::read(repo.dir.join(RECEIPT)).ok(), before);
    }
}

#[test]
fn a_receipt_named_like_a_staging_file_is_not_published_before_delivery() {
    let repo = fixture();
    // Keep stdout blocked after its first byte so publication can be observed independently.
    repo.write("docs/vision.md", &"x".repeat(2 * 1024 * 1024));
    let script = r#"exec "$1" agent-context worker --session "$2" --manifest ".target/agent-context/.manifest-$$-0.tmp" --area general"#;
    let mut child = Command::new("bash")
        .args([
            "-c",
            script,
            "agent-context-collision",
            env!("CARGO_BIN_EXE_stilra-dev"),
            SESSION,
        ])
        .current_dir(&repo.dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let destination = repo.dir.join(format!(
        ".target/agent-context/.manifest-{}-0.tmp",
        child.id()
    ));
    let mut stdout = child.stdout.take().unwrap();
    let mut prefix = [0];
    let first_byte = stdout.read_exact(&mut prefix);
    let published_early = destination.exists();
    drop(stdout);
    let output = child.wait_with_output().unwrap();
    assert!(
        first_byte.is_ok(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(prefix, [b'#']);
    assert!(
        !published_early,
        "receipt appeared before stdout delivery completed"
    );
    assert!(!output.status.success());
    assert!(!destination.exists());
    assert!(
        std::fs::read_dir(repo.dir.join(".target/agent-context"))
            .unwrap()
            .next()
            .is_none()
    );
}
