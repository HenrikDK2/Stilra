//! `session-cache`: key, validate and retain the session Nix store on an ephemeral runner.

use super::json_out::{dumps, num, obj, object_mut, pretty, set, text};
use super::{check, command, refs, required, runner_temp, temp_dir};
use crate::common::json::Json;
use crate::common::sha256::sha256;
use crate::common::{Result, finish};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn output_file() -> PathBuf {
    temp_dir().join("session-cache.json")
}

/// First `N.N[.N]` in the text as numbers; compares like a Python tuple.
pub fn version(text: &str) -> Result<Vec<u64>> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    for start in 0..bytes.len() {
        let first = digits(start);
        if first == 0 || bytes.get(start + first) != Some(&b'.') {
            continue;
        }
        let second = digits(start + first + 1);
        if second == 0 {
            continue;
        }
        let mut end = start + first + 1 + second;
        if bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
            end += 1 + digits(end + 1);
        }
        return text[start..end]
            .split('.')
            .map(|part| part.parse().map_err(|_| format!("missing version: {text}")))
            .collect();
    }
    Err(format!("missing version: {text}"))
}

fn save(report: &Json) -> Result<()> {
    let path = output_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&path, pretty(report) + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

fn prepare() -> Result<Json> {
    let installed = command("nix", &["--version"])?;
    if version(&installed)? < vec![2, 33] {
        return Err("session cache measurements require Nix 2.33 or newer".into());
    }
    if version(&command("sqlite3", &["--version"])?)? < vec![3, 37] {
        return Err("cache restoration requires SQLite 3.37 or newer".into());
    }
    let driver = command(
        "nix",
        &[
            "eval",
            "--raw",
            "--no-write-lock-file",
            ".#checks.x86_64-linux.session.driver.drvPath",
        ],
    )?;
    if !driver.starts_with("/nix/store/") || !driver.ends_with(".drv") {
        return Err(format!("invalid driver derivation: {driver}"));
    }
    let branch = sha256(required("GITHUB_REF")?.as_bytes());
    let runtime: Vec<String> = version(&installed)?.iter().map(u64::to_string).collect();
    let prefix = format!(
        "nix-session-v1-{}-{}-{}-{branch}-",
        required("RUNNER_OS")?,
        required("RUNNER_ARCH")?,
        runtime.join(".")
    );
    let name = driver.rsplit('/').next().unwrap_or(&driver);
    let key = format!("{prefix}{name}");
    let target = required("GITHUB_OUTPUT")?;
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&target)
        .and_then(|mut file| write!(file, "prefix={prefix}\nkey={key}\n"))
        .map_err(|e| format!("{target}: {e}"))?;
    println!("session cache key: {key}");
    Ok(obj(vec![
        ("schema_version", num(1.0)),
        ("key", text(&key)),
        ("prefix", text(&prefix)),
        ("driver_derivation", text(&driver)),
        ("nix", text(&installed)),
    ]))
}

fn database() -> Result<()> {
    let result = command(
        "sqlite3",
        &[
            "-readonly",
            "/nix/var/nix/db/db.sqlite",
            "PRAGMA integrity_check;",
        ],
    )?;
    if result != "ok" {
        return Err(format!("Nix database integrity check failed: {result}"));
    }
    Ok(())
}

/// `nix path-info --json` over the given arguments: path to narHash, narSize, references.
fn inventory(args: &[&str]) -> Result<Json> {
    let mut all = vec!["path-info", "--json", "--json-format", "2"];
    all.extend_from_slice(args);
    let parsed = Json::parse(&command("nix", &all)?)?;
    let Json::Obj(info) = parsed.get("info") else {
        return Err("Nix path-info did not return a path map".into());
    };
    let mut paths = Vec::new();
    for (path, entry) in info {
        let mut kept = Vec::new();
        for key in ["narHash", "narSize", "references"] {
            match entry.get(key) {
                Json::Null => return Err(format!("{path}: missing {key}")),
                value => kept.push((key.to_string(), value.clone())),
            }
        }
        paths.push((path.clone(), Json::Obj(kept)));
    }
    Ok(Json::Obj(paths))
}

fn size(paths: &Json) -> Json {
    let bytes: f64 = paths
        .fields()
        .iter()
        .filter_map(|(_, i)| i.get("narSize").as_f64())
        .sum();
    obj(vec![
        ("paths", num(paths.fields().len() as f64)),
        ("nar_bytes", num(bytes)),
    ])
}

fn environment(name: &str) -> Json {
    text(&std::env::var(name).unwrap_or_default())
}

fn validate(report: &mut Json) -> Result<()> {
    set(report, "reported_hit", environment("RESTORE_HIT"));
    set(report, "restored_key", environment("RESTORED_KEY"));
    save(report)?;
    let hit = report.get("reported_hit").as_str().unwrap_or("");
    let restored = report
        .get("restored_key")
        .as_str()
        .unwrap_or("")
        .to_string();
    if hit == "true" && restored.is_empty() {
        return Err("Nix cache was found but restoration did not complete".into());
    }
    let prefix = report.get("prefix").as_str().unwrap_or("");
    if !restored.is_empty() && !restored.starts_with(prefix) {
        return Err("Nix cache restoration returned an unexpected branch prefix".into());
    }
    database()?;
    // The DB hash comparison detects corruption; producer trust remains the GitHub ref boundary.
    check("nix", &["store", "verify", "--all", "--no-trust"])?;
    let store = size(&inventory(&["--all"])?);
    println!("session cache validated: {}", dumps(&store));
    set(report, "restored_store", store);
    Ok(())
}

fn retain(report: &mut Json) -> Result<()> {
    let link = runner_temp()?.join("stilra-session-driver");
    let resolved = std::fs::canonicalize(&link).map_err(|e| format!("{}: {e}", link.display()))?;
    let driver = resolved.to_string_lossy().into_owned();
    let before = inventory(&["--recursive", &driver])?;
    set(report, "driver_output", text(&driver));
    set(report, "driver_closure", before.clone());
    set(report, "store_before_gc", size(&inventory(&["--all"])?));
    let settings = Json::parse(&command("nix", &["config", "show", "--json"])?)?;
    let mut kept = Vec::new();
    for key in ["keep-derivations", "keep-outputs"] {
        match settings.get(key) {
            Json::Null => return Err(format!("nix config: missing {key}")),
            value => kept.push((key, value.clone())),
        }
    }
    set(report, "retention_settings", obj(kept));
    save(report)?;
    check("nix", &["store", "gc"])?;
    let after = inventory(&["--recursive", &driver])?;
    if after != before {
        return Err("session driver closure changed during garbage collection".into());
    }
    database()?;
    check(
        "nix",
        &["store", "verify", "--recursive", "--no-trust", &driver],
    )?;
    let store = size(&inventory(&["--all"])?);
    set(report, "store_after_gc", store.clone());
    let summary = obj(vec![("closure", size(&after)), ("store", store)]);
    println!("session cache retained: {}", dumps(&summary));
    Ok(())
}

fn phase(name: &str) -> Result<()> {
    let start = Instant::now();
    let mut report = if name == "prepare" {
        prepare()?
    } else {
        let path = output_file();
        let body =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut report = Json::parse(&body)?;
        match name {
            "validate" => validate(&mut report)?,
            "retain" => retain(&mut report)?,
            _ => refs::references(&mut report)?,
        }
        report
    };
    let seconds = object_mut(&mut report, "seconds");
    set(seconds, name, num(start.elapsed().as_secs_f64()));
    save(&report)
}

pub fn run(args: &[String]) -> ExitCode {
    finish(match args {
        [name] if ["prepare", "validate", "retain", "references"].contains(&name.as_str()) => {
            phase(name)
        }
        _ => Err("usage: stilra-dev session-cache prepare|validate|retain|references".into()),
    })
}

/// Final path component of a store path or bare store name.
pub fn base_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}
