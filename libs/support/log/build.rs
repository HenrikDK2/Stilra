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
    let reference = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "packed-refs"]
        .into_iter()
        .chain(reference.as_deref())
    {
        let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name]) else {
            continue;
        };

        let path = std::path::Path::new(&path);
        // Packing deletes loose refs. The next commit recreates one without
        // changing HEAD or packed-refs. Watch the nearest existing ref directory
        // until then, even when the branch name contains slashes.
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        } else if name.starts_with("refs/")
            && let Some(parent) = path.ancestors().skip(1).find(|parent| parent.is_dir())
        {
            println!("cargo:rerun-if-changed={}", parent.display());
        }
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
