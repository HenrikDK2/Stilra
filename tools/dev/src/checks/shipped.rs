//! Checks every program of nix/packages.nix the way its package is built.
//!
//! The other builds of this repository cannot see what breaks only there: they use the nightly
//! compiler of the dev shell, share the features of all crates, test switches included, and keep
//! debug assertions. Here each program gets the compiler of nix/rust-toolchain-release.toml, the
//! release profile and only the features it selects itself. A warning is an error.

use super::switches::shipped_crates;
use crate::common::{Result, finish, process, repo};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Set by the dev shell (flake.nix).
const TOOLCHAIN: &str = "STILRA_RELEASE_RUST";
const PIN: &str = "nix/rust-toolchain-release.toml";

/// Checks the programs of `package` in the workspace at `root`.
fn cargo_check(root: &Path, toolchain: &Path, package: &str) -> Result<Command> {
    let bin = toolchain.join("bin");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&inherited)))
            .map_err(|e| format!("PATH: {e}"))?;
    let mut command = Command::new(bin.join("cargo"));
    command
        .args(["check", "--quiet", "--release", "--locked", "--bins"])
        .args(["-p", package])
        .current_dir(root)
        .env("PATH", path)
        .env("CARGO_RESOLVER_FEATURE_UNIFICATION", "package")
        .env("CARGO_TARGET_DIR", root.join(".target/shipped"))
        .env("RUSTFLAGS", "-C force-frame-pointers=yes -D warnings")
        .env_remove("RUSTC")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTUP_TOOLCHAIN");

    Ok(command)
}

/// The packages whose programs do not build. Cargo prints why.
fn broken<'a>(
    root: &Path,
    toolchain: &Path,
    packages: impl IntoIterator<Item = &'a String>,
) -> Result<Vec<&'a str>> {
    let mut broken = Vec::new();

    for package in packages {
        let status = cargo_check(root, toolchain, package)?
            .status()
            .map_err(|e| format!("{}: {e}", toolchain.display()))?;

        if !status.success() {
            broken.push(package.as_str());
        }
    }

    Ok(broken)
}

/// The release compiler: from the dev shell, else the pinned toolchain of rustup.
fn toolchain(root: &Path) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(TOOLCHAIN) {
        return Ok(path.into());
    }

    let pin = std::fs::read_to_string(root.join(PIN)).map_err(|e| format!("{PIN}: {e}"))?;
    let channel = pin
        .lines()
        .find_map(|line| line.strip_prefix("channel = \"")?.strip_suffix('"'))
        .ok_or_else(|| format!("{PIN}: no channel"))?;
    let missing = || {
        format!(
            "check-shipped: no release compiler; run it in tools/scripts/dev/dev, or \
             `rustup toolchain install {channel}`"
        )
    };
    let cargo = process::stdout("rustup", &["which", "--toolchain", channel, "cargo"])
        .map_err(|_| missing())?;
    let cargo = String::from_utf8_lossy(&cargo);

    Path::new(cargo.trim())
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .ok_or_else(missing)
}

fn check() -> Result<()> {
    let toolchain = toolchain(repo::root())?;
    let packages = shipped_crates()?;
    let broken = broken(repo::root(), &toolchain, &packages)?;

    if !broken.is_empty() {
        return Err(format!(
            "check-shipped: {} of {} shipped packages do not build: {}",
            broken.len(),
            packages.len(),
            broken.join(", ")
        ));
    }

    println!("check-shipped: {} shipped packages ok", packages.len());

    Ok(())
}

pub fn run(_: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests;
