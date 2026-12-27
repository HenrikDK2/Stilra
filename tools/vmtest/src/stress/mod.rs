//! `stress SEED`: run the real branch stress pipeline in an offline, four-core NixOS guest.

pub mod archive;
pub mod command;
pub mod guest;
pub mod hidden;
pub mod timing;
pub mod verify;
pub mod worktree;

use crate::ensure;
use crate::jsonout::Value;
use guest::{
    check_sandbox, command as run_command, directories, prepare_repository, verify_shell_seed,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::Result;
use timing::phase;
use verify::verify;

pub const WORKLOAD: [&str; 14] = [
    "--windows",
    "1",
    "--firefox",
    "0",
    "--files",
    "0",
    "--terminals",
    "0",
    "--rounds",
    "0",
    "--size",
    "320x240",
    "--scale",
    "1",
];
pub const HIDDEN_WORKLOAD: [&str; 7] = [
    "--hidden-workspace",
    "--windows",
    "20",
    "--size",
    "640x360",
    "--scale",
    "1",
];
pub const HIDDEN_PHASES: [&str; 7] = [
    "empty baseline",
    "show windows",
    "hide workspace",
    "hidden idle",
    "return workspace",
    "destroy windows",
    "final baseline",
];
pub const MAIN_PHASES: [&str; 4] = ["spawn", "actions", "settle", "idle"];

fn manifests(results: &Path) -> Result<BTreeSet<PathBuf>> {
    let report = |error| format!("{}: {error}", results.display());
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(results).map_err(report)? {
        let entry = entry.map_err(report)?;
        if entry.file_type().map_err(report)?.is_dir() {
            let path = entry.path().join("manifest.json");
            if path.try_exists().map_err(report)? {
                found.insert(path);
            }
        }
    }
    Ok(found)
}

fn invoke(repository: &Path, reference: &str, args: &[String]) -> Result<()> {
    let mut words: Vec<String> = [
        "develop",
        "--offline",
        "--no-write-lock-file",
        "-c",
        "just",
        "stress",
        reference,
        "--runs",
        "1",
    ]
    .map(String::from)
    .into();
    words.extend_from_slice(args);
    let status = Command::new("nix")
        .args(&words)
        .current_dir(repository)
        .status()
        .map_err(|error| format!("nix: {error}"))?;
    ensure!(status.success(), "just stress {reference} failed: {status}");

    Ok(())
}

fn batch_text() -> String {
    let list = |words: &[&str]| Value::Arr(words.iter().map(|word| Value::from(*word)).collect());

    Value::Arr(vec![list(&WORKLOAD), list(&HIDDEN_WORKLOAD)]).compact()
}

pub fn run(seed: &Path) -> Result<()> {
    check_sandbox()?;
    let (origin, repository) = directories()?;
    let results = repository.join(".target/stress");
    prepare_repository(seed, &origin, &repository, &results)?;
    verify_shell_seed(seed, &results)?;
    let batch = results.join("head-workloads.json");
    std::fs::write(&batch, batch_text())
        .map_err(|error| format!("{}: {error}", batch.display()))?;
    let main_args: Vec<String> = std::iter::once("--")
        .chain(WORKLOAD)
        .map(String::from)
        .collect();
    let head_args = vec![
        "--workloads".to_string(),
        batch.to_string_lossy().into_owned(),
    ];
    let cases = [
        ("main", "main", vec![WORKLOAD.to_vec()], main_args),
        (
            "HEAD",
            "head",
            vec![WORKLOAD.to_vec(), HIDDEN_WORKLOAD.to_vec()],
            head_args,
        ),
    ];

    for (reference, selected, workloads, args) in cases {
        let before = manifests(&results)?;
        phase(&results, "invoke", Some(reference), || {
            invoke(&repository, reference, &args)
        })?;
        let added: Vec<PathBuf> = manifests(&results)?.difference(&before).cloned().collect();
        ensure!(added.len() == 1, "expected one new manifest: {added:?}");
        let revision = std::fs::read_to_string(Path::new(&seed).join(selected))
            .map_err(|error| error.to_string())?;
        verify(
            added[0].parent().unwrap_or(&results),
            reference,
            revision.trim(),
            &workloads,
        )?;
        ensure!(
            run_command("git", &["status", "--porcelain"], Some(&repository))?.is_empty(),
            "repository is dirty"
        );
        let worktrees = run_command(
            "git",
            &["worktree", "list", "--porcelain"],
            Some(&repository),
        )?;
        ensure!(
            worktrees.matches("worktree ").count() == 1,
            "leftover worktrees: {worktrees}"
        );
        ensure!(
            run_command(
                "git",
                &["for-each-ref", "refs/stilra/stress/"],
                Some(&repository)
            )?
            .is_empty(),
            "leftover stress refs"
        );
    }

    Ok(())
}
