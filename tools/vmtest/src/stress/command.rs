//! Check the command line the stress runner recorded for one run.

use crate::ensure;
use stilra_tool_common::Result;

pub const CACHED_SCRIPT: &str = r#"umask 077; source "$1"; shift; exec "$@""#;
pub const DEVENV: &str = "/home/stress/repository/.target/stilra-stress-build/devenv";

fn env_file(path: &str) -> bool {
    let name = path
        .strip_prefix(DEVENV)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.strip_suffix(".sh"));

    name.is_some_and(|hash| {
        hash.len() == 32
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The command inside the pinned dev environment, or an error.
///
/// Accepted: `nix develop .` (fresh evaluation) or the cached `nix print-dev-env` script
/// sourced by the exact umask 077 wrapper.
pub fn inner_command<'a>(
    command: &'a [String],
    workload: &[&str],
    index: u64,
) -> Result<&'a [String]> {
    let text = |at: usize| command.get(at).map(String::as_str);
    let inner = if command.len() >= 3 && command[..3] == ["nix", "develop", "."] {
        command
    } else {
        ensure!(command.len() >= 5, "command too short: {command:?}");
        ensure!(
            command[..3] == ["bash", "-c", CACHED_SCRIPT],
            "not the cached wrapper: {command:?}"
        );
        ensure!(
            text(3) == Some("bench-stress-ref"),
            "not bench-stress-ref: {command:?}"
        );
        ensure!(env_file(&command[4]), "bad environment file: {command:?}");
        &command[5..]
    };
    let mut expected: Vec<String> = vec!["just".into(), "bench-stress".into()];
    expected.extend(workload.iter().map(|word| word.to_string()));
    expected.extend([
        "--out".to_string(),
        format!(".target/stress/run-{index:03}"),
    ]);
    let tail = &inner[inner.len().saturating_sub(workload.len() + 4)..];
    ensure!(
        tail == expected.as_slice(),
        "unexpected inner command: {command:?}"
    );

    Ok(inner)
}
