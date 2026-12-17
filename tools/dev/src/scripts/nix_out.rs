//! `nix-out NAME`: print the store path of a flake package without evaluating the flake when
//! nothing changed.
//!
//! `nix build .#X` costs 1.5 s of evaluation even when the output exists. The result is kept as a
//! GC-rooted out-link `.target/dev-env/nix-out/<name>-<key>`; a later call with the same key only
//! reads that link. Key: `look` depends on the flake files only; the others also on the tracked
//! sources (HEAD tree plus the working-tree diff). Exit 1 with no output when the build fails.

use crate::common::sha256::Sha256;
use crate::common::{Result, finish, process};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Every regular file under `dir`, sorted by path bytes.
fn files_under(dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;

        if kind.is_dir() {
            files_under(&entry.path(), found)?;
        } else if kind.is_file() {
            found.push(entry.path());
        }
    }

    Ok(())
}

fn key(name: &str) -> Result<String> {
    let mut hash = Sha256::default();
    let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));

    for file in ["flake.nix", "flake.lock"] {
        hash.update(&read(Path::new(file))?);
    }

    let mut nix = Vec::new();
    files_under(Path::new("nix"), &mut nix)?;
    nix.sort_by(|a, b| {
        a.as_os_str()
            .as_encoded_bytes()
            .cmp(b.as_os_str().as_encoded_bytes())
    });

    for file in nix {
        hash.update(&read(&file)?);
    }

    if name != "look" {
        hash.update(&process::stdout("git", &["rev-parse", "HEAD^{tree}"])?);
        hash.update(&process::stdout("git", &["diff", "HEAD"])?);
    }

    Ok(hash.hex()[..16].to_string())
}

fn resolve(name: &str) -> Result<Option<PathBuf>> {
    let dir = Path::new(".target/dev-env/nix-out");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let link = dir.join(format!("{name}-{}", key(name)?));

    if link.is_symlink() && link.exists() {
        return std::fs::read_link(&link)
            .map(Some)
            .map_err(|e| e.to_string());
    }

    let prefix = format!("{name}-");

    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }

    let built = Command::new("nix")
        .arg("build")
        .arg("--out-link")
        .arg(&link)
        .arg(format!(".#{name}"))
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !built {
        return Ok(None);
    }

    std::fs::read_link(&link)
        .map(Some)
        .map_err(|e| e.to_string())
}

pub fn run(args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        eprintln!("usage: nix-out NAME");
        return ExitCode::FAILURE;
    };

    match resolve(name) {
        Ok(Some(path)) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::FAILURE,
        Err(message) => finish(Err(message)),
    }
}
