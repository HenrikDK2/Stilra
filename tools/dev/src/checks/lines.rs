//! Fail if a tracked source file exceeds 300 code lines.
//!
//! Files listed in scripts/checks/line-limit-exempt ("<lines> <path>") predate the rule:
//! they may not grow past the recorded size and must leave the list once split.

use crate::common::{Result, finish, git, repo};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

const LIMIT: usize = 300;
const EXEMPT: &str = "scripts/checks/line-limit-exempt";
const ROOTS: &[&str] = &["packages", "libs", "scripts", "tools"];

/// Code lines: non-blank, not starting with a comment marker. None for non-UTF-8 files.
fn count(path: &Path) -> Option<usize> {
    let source = std::fs::read_to_string(path).ok()?;

    let comment = if path.extension().is_some_and(|e| e == "rs") {
        "//"
    } else {
        "#"
    };

    Some(
        source
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with(comment))
            .count(),
    )
}

fn is_source(name: &str) -> bool {
    let path = Path::new(name);

    if !path.is_file() || name == EXEMPT {
        return false;
    }

    if path
        .extension()
        .is_some_and(|e| ["rs", "py", "sh"].iter().any(|k| e == *k))
    {
        return true;
    }

    let in_scripts = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|dir| dir == "scripts");

    let mut prefix = [0; 2];
    (in_scripts || path.starts_with("scripts"))
        && std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut prefix))
            .is_ok()
        && prefix == *b"#!"
}

pub(crate) fn budget(name: &str, exempt: &BTreeMap<String, usize>) -> Option<(usize, usize)> {
    let path = Path::new(name);
    if !ROOTS.iter().any(|root| path.starts_with(root)) || path.is_symlink() || !is_source(name) {
        return None;
    }
    Some((count(path)?, exempt.get(name).copied().unwrap_or(LIMIT)))
}

pub(crate) fn read_exempt() -> Result<BTreeMap<String, usize>> {
    let text =
        std::fs::read_to_string(repo::root().join(EXEMPT)).map_err(|e| format!("{EXEMPT}: {e}"))?;
    let mut exempt = BTreeMap::new();

    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let (size, path) = line
            .split_once(char::is_whitespace)
            .ok_or(format!("{EXEMPT}: bad line {line:?}"))?;
        let size = size
            .parse()
            .map_err(|_| format!("{EXEMPT}: bad size in {line:?}"))?;
        exempt.insert(path.trim().to_string(), size);
    }

    Ok(exempt)
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}

fn check() -> Result<()> {
    let exempt = read_exempt()?;
    let files = git::working_files(ROOTS)?;
    let mut bad = Vec::new();

    for name in files.iter().filter(|name| is_source(name)) {
        let Some(lines) = count(Path::new(name)) else {
            continue;
        };

        let cap = exempt.get(name).copied().unwrap_or(LIMIT);

        if lines > cap {
            let why = if exempt.contains_key(name) {
                format!("exempt at {cap}, may not grow")
            } else {
                format!("limit {LIMIT}")
            };
            bad.push(format!(
                "{name}: {lines} code lines ({why}); split by concern; never compact"
            ));
        } else if exempt.contains_key(name) && lines <= LIMIT {
            bad.push(format!(
                "{name}: now {lines} lines; remove it from {EXEMPT}"
            ));
        }
    }

    for path in exempt.keys().filter(|path| !files.contains(path)) {
        bad.push(format!(
            "{path}: listed in {EXEMPT} but gone; remove the line"
        ));
    }

    if !bad.is_empty() {
        return Err(format!("line limit:\n  {}", bad.join("\n  ")));
    }

    println!(
        "line limit ok ({} files, {} exempt)",
        files.len(),
        exempt.len()
    );

    Ok(())
}
