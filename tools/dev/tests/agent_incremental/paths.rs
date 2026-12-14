//! Manifest files stay in the local receipt tree without following symlinks.

use super::{
    RECEIPT, SESSION, assert_failed_without_update, context, continued, fixture, receipt, recorded,
    sources,
};
use std::os::unix::fs::symlink;

#[test]
fn unsafe_manifest_locations_are_rejected_for_reads_and_writes() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);

    for path in [
        "state.json",
        "AGENTS.md",
        ".target/other.json",
        ".target/agent-context/../other.json",
        "../outside.json",
        "/tmp/outside-context.json",
        "C:\\outside.json",
        ".target/agent-context/file\nname.json",
        ".target/agent-context",
    ] {
        for option in ["--since", "--manifest"] {
            let run = context(
                &repo,
                &[
                    "worker",
                    "--session",
                    SESSION,
                    option,
                    path,
                    "--area",
                    "general",
                ],
            );
            assert_failed_without_update(&repo, &run, &before);
        }
    }
}

#[test]
fn every_manifest_path_component_rejects_even_in_repository_symlinks() {
    for component in [".target", ".target/agent-context", RECEIPT] {
        let repo = fixture();
        recorded(&repo, &["--area", "general"]);
        let before = receipt(&repo);
        let original = repo.dir.join(component);
        let moved = repo.dir.join("moved-receipt-path");
        std::fs::rename(&original, &moved).unwrap();
        symlink(&moved, &original).unwrap();
        let read = continued(&repo, &["--area", "general"]);
        assert_failed_without_update(&repo, &read, &before);
        let write = context(
            &repo,
            &[
                "worker",
                "--session",
                SESSION,
                "--manifest",
                RECEIPT,
                "--area",
                "general",
            ],
        );
        assert_failed_without_update(&repo, &write, &before);
    }
}

#[test]
fn outside_manifest_symlinks_never_read_or_overwrite_their_target() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    let outside = repo.dir.parent().unwrap().join("outside-receipt.json");
    std::fs::write(&outside, &before).unwrap();
    let link = ".target/agent-context/outside.json";
    symlink(&outside, repo.dir.join(link)).unwrap();

    for option in ["--since", "--manifest"] {
        let run = context(
            &repo,
            &[
                "worker",
                "--session",
                SESSION,
                option,
                link,
                "--area",
                "general",
            ],
        );
        assert_failed_without_update(&repo, &run, &before);
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), before);
    }
}

#[test]
fn output_staging_failure_leaves_the_existing_receipt_and_stdout_untouched() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    repo.write(".target/agent-context/blocked", "ordinary file\n");
    let run = context(
        &repo,
        &[
            "worker",
            "--session",
            SESSION,
            "--since",
            RECEIPT,
            "--manifest",
            ".target/agent-context/blocked/new.json",
            "--area",
            "general",
        ],
    );
    assert_failed_without_update(&repo, &run, &before);
}

#[test]
fn nested_receipt_paths_support_creation_and_in_place_continuation() {
    let repo = fixture();
    let nested = ".target/agent-context/nested/session.json";
    let first = context(
        &repo,
        &[
            "worker",
            "--session",
            SESSION,
            "--manifest",
            nested,
            "--area",
            "general",
        ],
    );
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert!(repo.dir.join(nested).is_file());
    let next = context(
        &repo,
        &[
            "worker",
            "--session",
            SESSION,
            "--since",
            nested,
            "--manifest",
            nested,
            "--area",
            "general",
        ],
    );
    assert_eq!(next.code, 0, "{}", next.stderr);
    assert!(sources(&next.stdout).is_empty());
}
