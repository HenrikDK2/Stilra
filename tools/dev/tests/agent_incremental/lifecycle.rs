//! A receipt tracks delivered documents across changed and narrowing scopes.

use super::{
    RECEIPT, Repo, SESSION, context, continued, field, fixture, receipt, recorded, sha256, sources,
};

fn assert_totals(repo: &Repo, explanation: &str, required: &[&str], packet: &str) {
    let emitted_paths = sources(packet);
    let emitted = emitted_paths.len();
    let bodies: Vec<_> = required
        .iter()
        .map(|path| std::fs::read_to_string(repo.dir.join(path)).unwrap())
        .collect();
    let bytes: usize = bodies.iter().map(String::len).sum();
    let words: usize = bodies
        .iter()
        .map(|body| body.split_whitespace().count())
        .sum();
    let emitted_bodies: Vec<_> = required
        .iter()
        .zip(&bodies)
        .filter_map(|(path, body)| emitted_paths.contains(path).then_some(body))
        .collect();
    let emitted_bytes: usize = emitted_bodies.iter().map(|body| body.len()).sum();
    let emitted_words: usize = emitted_bodies
        .iter()
        .map(|body| body.split_whitespace().count())
        .sum();
    assert!(explanation.contains(&format!(
        "{} required, {emitted} emitted, {} reused documents",
        required.len(),
        required.len() - emitted
    )));
    assert!(explanation.contains(&format!("{bytes} source bytes, {words} source words")));
    assert!(explanation.contains(&format!(
        "{emitted_bytes} emitted source bytes, {emitted_words} emitted source words"
    )));
    assert!(explanation.contains(&format!("{} emitted packet bytes", packet.len())));
}

#[test]
fn initial_receipt_preserves_default_packet_and_records_exact_hashes() {
    let repo = fixture();
    let full = context(&repo, &["worker", "--area", "general"]);
    assert_eq!(full.code, 0, "{}", full.stderr);
    let saved = recorded(&repo, &["--area", "general"]);
    assert_eq!(saved.stdout, full.stdout);
    let manifest = receipt(&repo);
    assert_eq!(field(&manifest, "role"), "worker");
    assert_eq!(field(&manifest, "session"), SESSION);
    assert_eq!(
        field(&manifest, "packet_sha256"),
        sha256(saved.stdout.as_bytes())
    );

    for path in sources(&saved.stdout) {
        let body = std::fs::read(repo.dir.join(path)).unwrap();
        assert_eq!(field(&manifest, path), sha256(&body), "{path}");
    }

    assert!(!manifest.contains("docs/agents/LEAD.md"));
    assert!(!manifest.contains("docs/agents/README.md"));
}

#[test]
fn unchanged_and_changed_packets_update_the_same_receipt() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let unchanged = continued(&repo, &["--area", "general"]);
    assert_eq!(unchanged.code, 0, "{}", unchanged.stderr);
    assert!(sources(&unchanged.stdout).is_empty());
    assert!(unchanged.stdout.contains("No changed documents"));
    assert_eq!(
        field(&receipt(&repo), "packet_sha256"),
        sha256(unchanged.stdout.as_bytes())
    );
    let guide = "docs/vision.md";
    repo.write(guide, "# Revised vision\n\nChanged guidance.\n");
    let changed = continued(&repo, &["--area", "general"]);
    assert_eq!(changed.code, 0, "{}", changed.stderr);
    assert_eq!(sources(&changed.stdout), [guide]);
    assert!(changed.stdout.contains("Changed guidance."));
    assert_eq!(
        field(&receipt(&repo), "packet_sha256"),
        sha256(changed.stdout.as_bytes())
    );
    let next = continued(&repo, &["--area", "general"]);
    assert_eq!(next.code, 0, "{}", next.stderr);
    assert!(sources(&next.stdout).is_empty());
}

#[test]
fn expanding_and_narrowing_scope_retains_previously_delivered_documents() {
    let repo = fixture();
    let initial = recorded(&repo, &["--area", "general"]);
    let ui = context(&repo, &["worker", "--area", "ui"]);
    assert_eq!(ui.code, 0, "{}", ui.stderr);
    let known = sources(&initial.stdout);
    let expected: Vec<_> = sources(&ui.stdout)
        .into_iter()
        .filter(|path| !known.contains(path))
        .collect();
    assert!(!expected.is_empty());
    let expanded = continued(&repo, &["--area", "ui"]);
    assert_eq!(expanded.code, 0, "{}", expanded.stderr);
    assert_eq!(sources(&expanded.stdout), expected);
    let design = "docs/development/design.md";
    let design_hash = field(&receipt(&repo), design).to_string();
    let narrowed = continued(&repo, &["--area", "general"]);
    assert_eq!(narrowed.code, 0, "{}", narrowed.stderr);
    assert!(sources(&narrowed.stdout).is_empty());
    assert_eq!(field(&receipt(&repo), design), design_hash);
    let expanded_again = continued(&repo, &["--area", "ui"]);
    assert_eq!(expanded_again.code, 0, "{}", expanded_again.stderr);
    assert!(sources(&expanded_again.stdout).is_empty());
    let narrowed_again = continued(&repo, &["--area", "general"]);
    assert_eq!(narrowed_again.code, 0, "{}", narrowed_again.stderr);
    repo.write(
        design,
        "# Design\n\nChanged while outside the selected scope.\n",
    );
    let changed = continued(&repo, &["--area", "ui"]);
    assert_eq!(changed.code, 0, "{}", changed.stderr);
    assert_eq!(sources(&changed.stdout), [design]);
}

#[test]
fn source_fingerprints_include_trailing_whitespace_omitted_from_the_packet() {
    let repo = fixture();
    let guide = "docs/vision.md";
    recorded(&repo, &["--area", "general"]);
    let old_hash = field(&receipt(&repo), guide).to_string();
    let body = std::fs::read_to_string(repo.dir.join(guide)).unwrap();
    let padded = format!("{body}\n \t\n");
    repo.write(guide, &padded);
    let changed = continued(&repo, &["--area", "general"]);
    assert_eq!(changed.code, 0, "{}", changed.stderr);
    assert_eq!(sources(&changed.stdout), [guide]);
    let manifest = receipt(&repo);
    assert_eq!(field(&manifest, guide), sha256(padded.as_bytes()));
    assert_ne!(field(&manifest, guide), old_hash);
}

#[test]
fn preview_modes_validate_state_without_rewriting_it() {
    let repo = fixture();
    let full = recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    let required = sources(&full.stdout);
    let args = [
        "worker",
        "--session",
        SESSION,
        "--since",
        RECEIPT,
        "--area",
        "general",
    ];
    let preview = context(&repo, &args);
    assert_eq!(preview.code, 0, "{}", preview.stderr);
    let mut list_args = args.to_vec();
    list_args.push("--list");
    let list = context(&repo, &list_args);
    assert_eq!(list.code, 0, "{}", list.stderr);
    let listed: Vec<_> = list
        .stdout
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(listed, required);
    let mut explain_args = args.to_vec();
    explain_args.push("--explain");
    let explain = context(&repo, &explain_args);
    assert_eq!(explain.code, 0, "{}", explain.stderr);
    assert_totals(&repo, &explain.stdout, &required, &preview.stdout);
    assert!(!explain.stdout.contains("BODY:"));
    assert!(!explain.stdout.contains("WORKER_POLICY_UNIQUE"));
    assert_eq!(receipt(&repo), before);
}

#[test]
fn explanation_uses_current_source_totals_and_the_exact_mixed_delta_size() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    repo.write(
        "docs/vision.md",
        "# Ændret\n\nFresh guidance 🦊 with extra words.\n \t\n",
    );
    let full = context(&repo, &["worker", "--area", "ui"]);
    assert_eq!(full.code, 0, "{}", full.stderr);
    let required = sources(&full.stdout);
    let args = [
        "worker",
        "--session",
        SESSION,
        "--since",
        RECEIPT,
        "--area",
        "ui",
    ];
    let preview = context(&repo, &args);
    assert_eq!(preview.code, 0, "{}", preview.stderr);
    assert!(sources(&preview.stdout).len() > 1);
    assert!(sources(&preview.stdout).len() < required.len());
    let mut explain_args = args.to_vec();
    explain_args.push("--explain");
    let explain = context(&repo, &explain_args);
    assert_eq!(explain.code, 0, "{}", explain.stderr);
    assert_totals(&repo, &explain.stdout, &required, &preview.stdout);
    assert!(!explain.stdout.contains("Fresh guidance"));
    assert_eq!(receipt(&repo), before);
}
