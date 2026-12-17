//! `session-store`: save and restore the session Nix store through an uncompressed file://
//! binary cache, so actions/cache packs a few large NAR files instead of every store file.
//! Only paths added since `baseline` travel. Every failure is a warning: a missing or broken
//! cache only costs a rebuild.

use super::{status, temp_dir};
use crate::common::{Result, finish, process};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn baseline_file() -> PathBuf {
    temp_dir().join("session-store-baseline.txt")
}

fn paths() -> Result<BTreeSet<String>> {
    let out = process::stdout("nix", &["path-info", "--all"])?;
    Ok(String::from_utf8_lossy(&out)
        .split_whitespace()
        .map(str::to_string)
        .collect())
}

fn nix_copy(direction: &str, directory: &str, names: &[String], sudo: bool) -> Result<bool> {
    let uri = format!(
        "{}?compression=none&write-nar-listing=0",
        stilra_file_uri::encode(Path::new(directory))
    );
    let path = format!(
        "PATH={}",
        std::env::var("PATH").map_err(|_| "PATH is not set")?
    );
    let mut args: Vec<&str> = if sudo {
        vec!["sudo", "-E", "env", &path]
    } else {
        Vec::new()
    };
    args.extend(["nix", "copy", "--no-check-sigs", direction, &uri]);
    args.extend(names.iter().map(String::as_str));
    status(args[0], &args[1..])
}

fn baseline() -> Result<()> {
    let file = baseline_file();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let present = paths()?;
    let list: Vec<&str> = present.iter().map(String::as_str).collect();
    std::fs::write(&file, list.join("\n") + "\n")
        .map_err(|e| format!("{}: {e}", file.display()))?;
    println!("baseline: {} store paths", present.len());
    Ok(())
}

fn restore(directory: &str) -> Result<()> {
    let started = Instant::now();
    if !Path::new(directory).join("nix-cache-info").exists() {
        println!("session store: nothing to import");
        return Ok(());
    }
    let names = ["--all".to_string()];
    if !(nix_copy("--from", directory, &names, false)?
        || nix_copy("--from", directory, &names, true)?)
    {
        println!("::warning::Session store import failed; rebuilding");
    }
    println!(
        "session store imported in {:.0}s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

fn save(directory: &str) -> Result<()> {
    let started = Instant::now();
    let known: BTreeSet<String> = std::fs::read_to_string(baseline_file())
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let names: Vec<String> = paths()?.difference(&known).cloned().collect();
    std::fs::create_dir_all(directory).map_err(|e| format!("{directory}: {e}"))?;
    if names.is_empty() || !nix_copy("--to", directory, &names, false)? {
        println!("::warning::Session store export failed; nothing cached");
        let _ = std::fs::remove_file(Path::new(directory).join("nix-cache-info"));
        return Ok(());
    }
    println!(
        "session store exported {} paths in {:.0}s",
        names.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(match args {
        [phase] if phase == "baseline" => baseline(),
        [phase, directory] if phase == "restore" => restore(directory),
        [phase, directory] if phase == "save" => save(directory),
        _ => Err("usage: stilra-dev session-store baseline | restore DIR | save DIR".into()),
    })
}
