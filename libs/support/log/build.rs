use std::process::Command;

/// Development and test builds carry this constant: reading the revision would rerun this
/// script, and so rebuild every user of stilra-log, on each commit.
const UNSTAMPED: &str = "dev";

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The checked-out revision; the script reruns when HEAD moves.
fn revision() -> Option<String> {
    for name in ["HEAD", "packed-refs"] {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name])
            && std::path::Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }

    if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            &reference,
        ])
        && std::path::Path::new(&path).exists()
    {
        println!("cargo:rerun-if-changed={path}");
    }

    git(&["rev-parse", "HEAD"])
}

fn main() {
    println!("cargo:rerun-if-env-changed=STILRA_BUILD_COMMIT");
    println!("cargo:rerun-if-changed=build.rs");
    // Nix sets the commit; other optimized builds (release, bench-fast, vmtest) read it from git.
    let optimized = std::env::var("PROFILE").is_ok_and(|profile| profile == "release");
    let commit = match std::env::var("STILRA_BUILD_COMMIT") {
        Ok(commit) => commit,
        Err(_) if optimized => revision().unwrap_or_else(|| "unknown".into()),
        Err(_) => UNSTAMPED.into(),
    };
    println!("cargo:rustc-env=STILRA_BUILD_COMMIT={commit}");
}
