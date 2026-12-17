//! `session-prune`: keep substitutable paths out of the session Nix store cache and restore them
//! by substitution. `prune` deletes closure paths signed by cache.nixos.org after the driver
//! closure is retained (a record of them goes into the store) and remembers them; `after-restore`
//! and `after-save` substitute them again. Any failure of `prune` restores the full store first,
//! so the cache is saved whole and the job still passes.

use super::{check, command, runner_temp, temp_dir};
use crate::common::json::Json;
use crate::common::{Result, finish};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const STORE: &str = "/nix/store";
const SIGNER: &str = "cache.nixos.org-1:";
const RECORD: &str = "session-pruned-paths";

fn local() -> PathBuf {
    temp_dir().join("session-pruned.txt")
}

/// `STORE / name`: an absolute name stays as it is.
fn store_path(name: &str) -> String {
    if name.starts_with('/') {
        name.to_string()
    } else {
        format!("{STORE}/{name}")
    }
}

fn realise(names: &[String]) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = names.iter().map(|n| store_path(n)).collect();
    let mut args = vec!["--realise"];
    args.extend(paths.iter().map(String::as_str));
    check("nix-store", &args)
}

/// Store entries of the pruned-paths record, in path order.
fn records() -> Vec<PathBuf> {
    let suffix = format!("-{RECORD}");
    let mut found: Vec<PathBuf> = std::fs::read_dir(STORE)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(&suffix) && !name.starts_with('.')
        })
        .map(|e| e.path())
        .collect();
    found.sort_unstable();
    found
}

fn recorded() -> Vec<String> {
    records()
        .last()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

fn substitutable(info: &Json, driver: &str) -> Vec<String> {
    let mut names: Vec<String> = info
        .fields()
        .iter()
        .filter(|(name, meta)| {
            store_path(name) != driver
                && meta
                    .get("signatures")
                    .items()
                    .iter()
                    .any(|s| s.as_str().is_some_and(|s| s.starts_with(SIGNER)))
        })
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names
}

fn delete_all(names: &[String], temp: &Path) -> Result<()> {
    for stale in records() {
        check(
            "nix",
            &[
                "store",
                "delete",
                "--ignore-liveness",
                &stale.to_string_lossy(),
            ],
        )?;
    }
    let record = temp.join(RECORD);
    std::fs::write(&record, names.join("\n") + "\n")
        .map_err(|e| format!("{}: {e}", record.display()))?;
    check(
        "nix",
        &[
            "store",
            "add-file",
            "--name",
            RECORD,
            &record.to_string_lossy(),
        ],
    )?;
    for batch in names.chunks(200) {
        let paths: Vec<String> = batch.iter().map(|n| store_path(n)).collect();
        let mut args = vec!["store", "delete", "--ignore-liveness"];
        args.extend(paths.iter().map(String::as_str));
        check("nix", &args)?;
    }
    Ok(())
}

fn prune() -> Result<()> {
    let temp = runner_temp()?;
    let link = temp.join("stilra-session-driver");
    let resolved = std::fs::canonicalize(&link).map_err(|e| format!("{}: {e}", link.display()))?;
    let driver = resolved.to_string_lossy().into_owned();
    let listing = command(
        "nix",
        &[
            "path-info",
            "--recursive",
            "--json",
            "--json-format",
            "2",
            &driver,
        ],
    )?;
    let info = Json::parse(&listing)?.get("info").clone();
    let names = substitutable(&info, &driver);
    let file = local();
    std::fs::write(&file, names.join("\n") + "\n")
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let kept = match delete_all(&names, &temp) {
        Ok(()) => names.len(),
        Err(error) => {
            println!("prune failed ({error}); restoring the full store");
            realise(&names)?;
            0
        }
    };
    println!("pruned {kept} of {} closure paths", info.fields().len());
    Ok(())
}

fn after_save() -> Result<()> {
    let names: Vec<String> = std::fs::read_to_string(local())
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    realise(&names)?;
    let link = runner_temp()?.join("stilra-session-driver");
    check(
        "nix",
        &["path-info", "--recursive", &link.to_string_lossy()],
    )
}

fn after_restore() -> Result<()> {
    let names = recorded();
    println!("restoring {} substitutable paths", names.len());
    realise(&names)
}

pub fn run(args: &[String]) -> ExitCode {
    finish(match args {
        [phase] if phase == "prune" => prune(),
        [phase] if phase == "after-save" => after_save(),
        [phase] if phase == "after-restore" => after_restore(),
        _ => Err("usage: stilra-dev session-prune prune|after-save|after-restore".into()),
    })
}
