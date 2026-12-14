//! Limits count the exact packet and never truncate required guidance.

use super::{
    RECEIPT, SESSION, assert_failed_without_update, context, continued, field, fixture, receipt,
    recorded, sha256,
};

#[test]
fn full_packet_limit_counts_utf8_bytes_and_framing_exactly() {
    let repo = fixture();
    repo.write("docs/vision.md", "# Vision\n\næ 🦊 guidance\n \t\n");
    let full = context(&repo, &["worker", "--area", "general"]);
    assert_eq!(full.code, 0, "{}", full.stderr);
    assert!(full.stdout.len() > full.stdout.chars().count());
    let exact = full.stdout.len().to_string();
    let short = (full.stdout.len() - 1).to_string();

    for limit in ["0", short.as_str()] {
        let failed = context(
            &repo,
            &[
                "worker",
                "--session",
                SESSION,
                "--manifest",
                RECEIPT,
                "--max-bytes",
                limit,
                "--area",
                "general",
            ],
        );
        assert_ne!(failed.code, 0);
        assert!(failed.stdout.is_empty());
        assert!(!repo.dir.join(RECEIPT).exists());
    }

    let success = context(
        &repo,
        &[
            "worker",
            "--session",
            SESSION,
            "--manifest",
            RECEIPT,
            "--max-bytes",
            &exact,
            "--area",
            "general",
        ],
    );
    assert_eq!(success.code, 0, "{}", success.stderr);
    assert_eq!(success.stdout, full.stdout);
    assert_eq!(
        field(&receipt(&repo), "packet_sha256"),
        sha256(success.stdout.as_bytes())
    );
    let without_manifest = context(
        &repo,
        &["worker", "--max-bytes", &exact, "--area", "general"],
    );
    assert_eq!(without_manifest.code, 0, "{}", without_manifest.stderr);
    assert_eq!(without_manifest.stdout, full.stdout);
}

#[test]
fn delta_budget_failure_preserves_state_then_exact_limit_delivers_the_full_delta() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    repo.write("docs/vision.md", "# Changed guidance\n\nLæs dette 🦊.\n");
    let before = receipt(&repo);
    let preview = context(
        &repo,
        &[
            "worker",
            "--session",
            SESSION,
            "--since",
            RECEIPT,
            "--area",
            "general",
        ],
    );
    assert_eq!(preview.code, 0, "{}", preview.stderr);
    let exact = preview.stdout.len().to_string();
    let short = (preview.stdout.len() - 1).to_string();

    for limit in ["0", short.as_str()] {
        let failed = continued(&repo, &["--area", "general", "--max-bytes", limit]);
        assert_failed_without_update(&repo, &failed, &before);
    }

    let success = continued(&repo, &["--area", "general", "--max-bytes", &exact]);
    assert_eq!(success.code, 0, "{}", success.stderr);
    assert_eq!(success.stdout, preview.stdout);
    assert_eq!(
        field(&receipt(&repo), "packet_sha256"),
        sha256(success.stdout.as_bytes())
    );
}

#[test]
fn metadata_modes_reject_receipt_writes_and_delivery_limits() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);

    for mode in ["--list", "--explain"] {
        for extra in [["--manifest", RECEIPT], ["--max-bytes", "0"]] {
            let run = context(
                &repo,
                &[
                    "worker",
                    "--session",
                    SESSION,
                    "--since",
                    RECEIPT,
                    mode,
                    extra[0],
                    extra[1],
                    "--area",
                    "general",
                ],
            );
            assert_failed_without_update(&repo, &run, &before);
        }
    }
}

#[test]
fn missing_negative_nonnumeric_and_overflowing_limits_fail_without_output() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    let missing = context(&repo, &["worker", "--area", "general", "--max-bytes"]);
    assert_failed_without_update(&repo, &missing, &before);

    for limit in ["-1", "not-a-number", "999999999999999999999999999999999999"] {
        let run = continued(&repo, &["--area", "general", "--max-bytes", limit]);
        assert_failed_without_update(&repo, &run, &before);
    }
}
