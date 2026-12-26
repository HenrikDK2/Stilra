//! What opt-verify exercises: changed paths, the switches in them and the steps they affect.

use crate::common::{Result, shlex};
use regex_lite::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

pub const BASE: &str = "origin/dev";
const STILRA_DEV: &str = "tools/scripts/dev/stilra-dev";
const SITE: &str = r#"opt(_pick)?!\("[^"]+""#;

fn site_regex() -> Regex {
    Regex::new(r#"(opt|opt_pick)!\("([^"]+)""#).expect("static pattern")
}

fn git_lines(args: &[&str]) -> Result<Vec<String>> {
    let out = Command::new("git")
        .args(args)
        .current_dir(crate::common::repo::root())
        .output()
        .map_err(|error| format!("git: {error}"))?;

    if !out.status.success() {
        return Err(format!("git {} failed", args.join(" ")));
    }

    let paths = std::str::from_utf8(&out.stdout).map_err(|error| error.to_string())?;
    Ok(paths
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Paths changed vs origin/dev (committed on HEAD), in the working tree, or untracked.
pub fn changed_paths_with(git: &dyn Fn(&[&str]) -> Result<Vec<String>>) -> Result<Vec<String>> {
    let base = format!("{BASE}...HEAD");
    let mut found = BTreeSet::new();

    for args in [
        vec!["diff", "--no-renames", "--name-only", "-z", base.as_str()],
        vec!["diff", "--no-renames", "--name-only", "-z", "HEAD"],
        vec!["ls-files", "-z", "--others", "--exclude-standard"],
    ] {
        found.extend(git(&args)?);
    }

    Ok(found.into_iter().collect())
}

pub fn changed_paths() -> Result<Vec<String>> {
    changed_paths_with(&git_lines)
}

fn grep_sites(extra: &[&str]) -> Result<String> {
    let mut args = vec!["grep", "--untracked", "-hoE", SITE, "--"];
    args.extend_from_slice(extra);
    let out = Command::new("git")
        .args(&args)
        .current_dir(crate::common::repo::root())
        .output()
        .map_err(|error| format!("git grep: {error}"))?;
    if !matches!(out.status.code(), Some(0 | 1)) {
        return Err(format!(
            "git grep: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|error| error.to_string())
}

/// Switch names named by `opt!(` / `opt_pick!(` in grep output.
pub fn names_in(text: &str) -> Vec<String> {
    let found: BTreeSet<String> = site_regex()
        .captures_iter(text)
        .map(|m| m[2].to_owned())
        .collect();

    found.into_iter().collect()
}

/// Switch names with an opt!/opt_pick! site in the changed `paths` (Rust files that still exist).
pub fn touched_switches(paths: &[String]) -> Result<Vec<String>> {
    touched_switches_at(crate::common::repo::root(), paths)
}

fn touched_switches_at(root: &Path, paths: &[String]) -> Result<Vec<String>> {
    let mut found = BTreeSet::new();
    for file in paths.iter().filter(|file| file.ends_with(".rs")) {
        let path = root.join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => found.extend(names_in(&text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {}
            Err(error) => return Err(format!("{file}: {error}")),
        }
    }
    Ok(found.into_iter().collect())
}

/// Of `names`, those with an opt! gate but no opt_pick! branch in grep output `text`.
pub fn gate_only_in(text: &str, names: &[String]) -> Vec<String> {
    let (mut gates, mut picks) = (BTreeSet::new(), BTreeSet::new());

    for m in site_regex().captures_iter(text) {
        let set = if &m[1] == "opt_pick" {
            &mut picks
        } else {
            &mut gates
        };
        set.insert(m[2].to_owned());
    }

    let wanted: BTreeSet<&String> = names.iter().collect();

    gates
        .difference(&picks)
        .filter(|n| wanted.contains(n))
        .cloned()
        .collect()
}

/// Switches with an opt! gate but no opt_pick! branch: side effects, measured not compared.
pub fn gate_only(names: &[String]) -> Result<Vec<String>> {
    Ok(gate_only_in(
        &grep_sites(&["*.rs", ":!libs/platform/sys/src/opt.rs"])?,
        names,
    ))
}

/// Entries per switch name from a profiler.json `opt_switches` list (sites summed).
pub fn profile_hits(path: &str) -> Result<BTreeMap<String, i64>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let data = crate::common::json::Json::parse(&text)?;
    let mut hits = BTreeMap::new();

    for site in data.get("opt_switches").items() {
        let name = site.get("name").as_str().unwrap_or_default().to_owned();
        *hits.entry(name).or_insert(0) += site.get("hits").as_f64().unwrap_or(0.0) as i64;
    }

    Ok(hits)
}

fn stilra_dev(args: &[&str]) -> Result<String> {
    let out = Command::new(crate::common::repo::root().join(STILRA_DEV))
        .args(args)
        .output()
        .map_err(|error| format!("{STILRA_DEV}: {error}"))?;

    if !out.status.success() {
        return Err(format!("{STILRA_DEV} {} failed", args.join(" ")));
    }

    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every registered switch with a site, from `stilra-dev opt list`.
pub fn switch_names() -> Result<Vec<String>> {
    let text = stilra_dev(&["opt", "list"])?;
    let names: BTreeSet<String> = text
        .lines()
        .filter_map(|line| line.split('\t').nth(1).map(str::to_owned))
        .collect();

    Ok(names.into_iter().collect())
}

/// Whether the wm-pixels scenes can be affected by `paths`: journey and test files, docs and
/// tooling cannot change rendered pixels.
pub fn pixels_applicable(paths: &[String]) -> bool {
    let inert = |path: &String| {
        let path = Path::new(path);
        let first = path
            .components()
            .next()
            .and_then(|c| c.as_os_str().to_str());
        path.components().any(|c| c.as_os_str() == "tests")
            || matches!(first, Some("docs" | "tools"))
            || matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("md" | "py" | "sh")
            )
    };

    !paths.iter().all(inert)
}

/// The `just ...` lines of `stilra-dev affected`, plus the wm-pixels run when it applies.
pub fn steps(paths: &[String], pixels: bool) -> Result<Vec<Vec<String>>> {
    let mut args = vec!["affected"];
    args.extend(paths.iter().map(String::as_str));
    let text = stilra_dev(&args)?;
    let mut found: Vec<Vec<String>> = text
        .lines()
        .filter(|l| l.starts_with("just "))
        .map(shlex::split)
        .collect();

    if pixels && !pixels_applicable(paths) {
        println!("opt-verify: wm-pixels not applicable to these paths; skipped");
    } else if pixels {
        found.push(
            [STILRA_DEV, "wm-pixels", "PIXEL_DIR"]
                .map(String::from)
                .to_vec(),
        );
    }

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn switch_selection_reads_untracked_and_spaced_sources() {
        let temp = TempDir::new("opt-paths");
        temp.write("new file.rs", "let enabled = opt!(\"fresh\");");
        let paths = ["new file.rs", "deleted.rs"].map(String::from);
        assert_eq!(touched_switches_at(temp.path(), &paths).unwrap(), ["fresh"]);
        std::fs::create_dir(temp.join("directory.rs")).unwrap();
        assert!(touched_switches_at(temp.path(), &["directory.rs".into()]).is_err());
    }
}
