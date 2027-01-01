//! Module structure: where a module's file lives, and which way the compositor's modules depend.
//!
//! - A module's file sits where Rust looks for it. `#[path]` hides that, so only tests may use
//!   it. The ones left are in structure/path-modules.txt, as `FILE PATH`.
//! - In the compositor crate `handlers` and `backend` use `commit`, `render`, `capture`,
//!   `scanout` and `window_management`, and those use `state`, never the other way round. The
//!   files that still do are in structure/upward.txt, as `FILE MODULE`. `State` and `Surface` own
//!   a part of every layer, so the files that define them are expected to stay there. Method
//!   calls are not seen, only names.
//!
//! Both lists may only shrink: a new entry fails, and so does one that no longer applies.

mod source;

use super::allowlist::entries;
use super::ellipsis::is_test;
use super::report::{CONTRACTS, STYLE, finding, locate};
use crate::common::{Result, finish, git, repo};
use source::Source;
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

const LISTS: &str = "tools/dev/src/checks/structure";
const COMPOSITOR: &str = "packages/stilra-wm/main/src/";
/// Layers of the compositor's modules, lowest first. Modules that are not named here are free.
const LAYERS: [&[&str]; 3] = [
    &["state"],
    &[
        "commit",
        "render",
        "capture",
        "scanout",
        "window_management",
    ],
    &["handlers", "backend"],
];

fn layer(module: &str) -> Option<usize> {
    LAYERS.iter().position(|modules| modules.contains(&module))
}

fn read(file: &str) -> Result<String> {
    std::fs::read_to_string(repo::root().join(file)).map_err(|e| format!("{file}: {e}"))
}

/// `FILE PATH` of every `#[path]` module outside tests.
fn path_modules() -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();

    for file in git::files_matching(r"\bpath *= *.", &["*.rs"])? {
        if !is_test(&file) {
            let text = read(&file)?;
            let paths = Source::parse(&text).paths;
            found.extend(paths.iter().map(|path| format!("{file} {path}")));
        }
    }

    Ok(found)
}

/// The path of a compositor source file's module: `render/gpu/mod.rs` is `render`, `gpu`.
fn module_path(inside: &str) -> Vec<&str> {
    let path = inside.strip_suffix(".rs").unwrap_or(inside);

    path.strip_suffix("/mod")
        .unwrap_or(path)
        .split('/')
        .collect()
}

/// The modules of a higher layer that a source file of the compositor names. `imported` maps the
/// names the crate root imports to the module they come from.
fn upward(inside: &str, text: &str, imported: &BTreeMap<String, String>) -> BTreeSet<String> {
    let path = module_path(inside);
    let Some(own) = layer(path[0]) else {
        return BTreeSet::new();
    };

    Source::parse(text)
        .names_from_root(path.len())
        .map(|name| imported.get(name).map_or(name, String::as_str))
        .filter(|module| layer(module).is_some_and(|other| other > own))
        .map(String::from)
        .collect()
}

/// `FILE MODULE` of every compositor file that uses a module of a higher layer.
fn upward_uses() -> Result<BTreeSet<String>> {
    let imported = source::imports(&read(&format!("{COMPOSITOR}lib.rs"))?);
    let mut found = BTreeSet::new();

    for file in git::working_files(&[COMPOSITOR])? {
        let Some(inside) = file.strip_prefix(COMPOSITOR) else {
            continue;
        };

        // A deleted file stays listed until the deletion is staged.
        if inside.ends_with(".rs") && !is_test(&file) && repo::root().join(&file).is_file() {
            let modules = upward(inside, &read(&file)?, &imported);
            found.extend(modules.iter().map(|module| format!("{file} {module}")));
        }
    }

    Ok(found)
}

/// Compare what was found with the list in `name`; `describe` words one new entry.
fn compare(
    found: &BTreeSet<String>,
    name: &str,
    describe: impl Fn(&str, &str) -> String,
) -> Result<Vec<String>> {
    let list = format!("{LISTS}/{name}");
    let listed = entries(&read(&list)?);
    let new = found.difference(&listed).map(|entry| {
        let (file, what) = entry.split_once(' ').unwrap_or((entry, ""));
        describe(file, what)
    });
    let stale = listed
        .difference(found)
        .map(|entry| format!("{entry}: no longer applies; remove it from {list}"));

    Ok(new.chain(stale).collect())
}

pub fn check() -> Result<()> {
    let mut issues = compare(&path_modules()?, "path-modules.txt", |file, path| {
        finding(
            &locate(file, path),
            "path-module",
            &format!("`#[path = \"{path}\"]` hides where the module lives"),
            "move the file to where `mod` looks for it and drop the attribute",
            STYLE,
        )
    })?;
    issues.extend(compare(&upward_uses()?, "upward.txt", |file, module| {
        finding(
            &format!("{file}:1"),
            "upward-module",
            &format!("uses `{module}`, a higher layer of the compositor"),
            "pass in what it needs, or move the code to the layer that owns it",
            CONTRACTS,
        )
    })?);

    if issues.is_empty() {
        return Ok(());
    }

    Err(issues.join("\n"))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod tests;
