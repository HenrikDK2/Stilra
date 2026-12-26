//! Source scan of the crate-graph check: unsafe opt-outs, banned idioms, cross-package includes.

use super::crates::{Graph, LIBS, SYS_EDGES, group_of};
use super::report::{CONTRACTS, finding, locate};
use crate::common::cargo::Package;
use crate::common::repo;
use crate::common::scan::{Tok, any, files_with_extension, find_all};
use std::collections::BTreeMap;
use std::path::Path;

/// Files outside the sys crates allowed to opt out of `unsafe_code`: path, reason.
const UNSAFE_FILES: &[(&str, &str)] = &[
    (
        "libs/support/trace/tests/session_disk.rs",
        "test sets the environment before threads start",
    ),
    (
        "libs/support/unit-macros/src/lib.rs",
        "unit tests register through `.init_array` (`link_section`), as a libtest harness lists them",
    ),
    (
        "tools/launcher/src/sys.rs",
        "rustc-only launcher declares access, openat and unlinkat itself",
    ),
];
const SOURCE_MAP: &str = "docs/reference/source-map.md";
const FILE_URI_OWNER: &str = "libs/platform/file-uri/src/lib.rs";

fn unsafe_opt_out(text: &str) -> bool {
    ["#[", "#!["].iter().any(|open| {
        ["allow", "expect"].iter().any(|attribute| {
            let pattern = [
                Tok::Lit(open),
                Tok::Lit(attribute),
                Tok::Lit("("),
                Tok::Space,
                Tok::Lit("unsafe_code"),
                Tok::WordEnd,
            ];
            any(text, open, &pattern)
        })
    })
}

fn banned_file_uri(text: &str) -> bool {
    let format = [
        Tok::Lit("format!"),
        Tok::Space,
        Tok::Lit("("),
        Tok::Space,
        Tok::Lit("\"file://{"),
    ];
    let push = [Tok::Lit("push_str("), Tok::Space, Tok::Lit("\"file://\"")];

    any(text, "format!", &format) || any(text, "push_str(", &push)
}

fn symlink_exists_probe(text: &str) -> bool {
    let pattern = [
        Tok::Lit(".symlink_metadata()"),
        Tok::Space,
        Tok::Lit(".is_ok()"),
    ];

    any(text, ".symlink_metadata()", &pattern)
}

/// Include targets with the directory they resolve against: files against their own
/// directory, wayland-scanner macros against the crate manifest directory.
fn includes(text: &str) -> (Vec<&str>, Vec<&str>) {
    let mut from_file = Vec::new();

    for name in ["include_str!(", "include_bytes!(", "include!("] {
        from_file.extend(find_all(
            text,
            name,
            &[Tok::Lit(name), Tok::Space, Tok::Quoted],
        ));
    }

    let path = [
        Tok::Lit("#[path"),
        Tok::Space,
        Tok::Lit("="),
        Tok::Space,
        Tok::Quoted,
        Tok::Lit("]"),
    ];
    from_file.extend(find_all(text, "#[path", &path));
    let mut from_crate = Vec::new();

    for name in [
        "generate_interfaces!(",
        "generate_client_code!(",
        "generate_server_code!(",
    ] {
        from_crate.extend(find_all(
            text,
            name,
            &[Tok::Lit(name), Tok::Space, Tok::Quoted],
        ));
    }

    (from_file, from_crate)
}

fn source_problems(name: &str, relative: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let sys = SYS_EDGES.iter().any(|(sys, _)| *sys == name);
    let listed = UNSAFE_FILES.iter().any(|(path, _)| *path == relative);

    if !sys && !listed && unsafe_opt_out(text) {
        problems.push(finding(
            &locate(relative, "unsafe_code"),
            "unsafe-outside-sys",
            "unsafe_code is opted out outside UNSAFE_CRATES",
            "move the unsafe call behind a sys crate",
            CONTRACTS,
        ));
    }

    if symlink_exists_probe(text) {
        problems.push(finding(
            &locate(relative, ".symlink_metadata()"),
            "symlink-probe",
            "symlink_metadata().is_ok() hides lookup errors",
            "call file_tree::entry_exists to keep the error",
            CONTRACTS,
        ));
    }

    if relative != FILE_URI_OWNER && banned_file_uri(text) {
        problems.push(finding(
            &locate(relative, "file://"),
            "file-uri",
            "file URI built by hand",
            "call stilra_os::file_uri::encode(path)",
            CONTRACTS,
        ));
    }

    problems
}

fn reach_problem(graph: &Graph, owner: &str, source: &str, target: &Path) -> Option<String> {
    let relative = repo::relative(target)?;
    let shown = relative.display();

    match group_of(relative) {
        Ok(other) if other != graph.groups[owner] && other != LIBS => {
            Some(format!("{source} reads {shown}"))
        }
        Ok(_) => None,
        Err(why) => Some(format!("{source} reads {shown}: {why}")),
    }
}

/// Each crate root (`src/lib.rs`, `src/main.rs`) opens with a `//!` line saying what the crate is for.
fn root_problems(package: &Package, problems: &mut Vec<String>) {
    for root in ["src/lib.rs", "src/main.rs"] {
        let path = package.directory().join(root);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                problems.push(format!("{}: {error}", path.display()));
                continue;
            }
        };

        if lacks_purpose(&text) {
            let file = repo::relative(&path).unwrap_or(&path).display().to_string();
            problems.push(finding(
                &format!("{file}:1"),
                "crate-purpose",
                &format!("{} root has no leading //! purpose line", package.name),
                "add a one-line //! comment saying what the crate is for, worded as in the source map",
                SOURCE_MAP,
            ));
        }
    }
}

/// True when the root's first item-level line is not a `//!` crate comment. Blank lines and
/// inner attributes (`#![...]`) may come first.
fn lacks_purpose(text: &str) -> bool {
    text.lines()
        .map(str::trim_start)
        .find(|line| !line.is_empty() && !line.starts_with("#!["))
        .is_none_or(|line| !line.starts_with("//!"))
}

/// Scan every workspace source; returns include-file -> crates that read it, and appends
/// problems. The map feeds change-to-crate resolution in the lint driver.
pub fn scan(
    graph: &Graph,
    problems: &mut Vec<String>,
    sources: &mut super::crates::thin::Sources,
) -> BTreeMap<String, Vec<String>> {
    let mut references: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for (name, package) in &graph.packages {
        let crate_dir = package.directory();
        root_problems(package, problems);

        let files = match files_with_extension(crate_dir, "rs") {
            Ok(files) => files,
            Err(error) => {
                problems.push(error);
                continue;
            }
        };

        for source in files {
            let Some(local) = sources.relative(name, &source) else {
                continue;
            };

            let text = match std::fs::read_to_string(&source) {
                Ok(text) => text,
                Err(error) => {
                    problems.push(format!("{}: {error}", source.display()));
                    continue;
                }
            };

            sources.count(name, local, &text);

            let relative = repo::relative(&source)
                .unwrap_or(&source)
                .display()
                .to_string();
            problems.extend(source_problems(name, &relative, &text));
            let (from_file, from_crate) = includes(&text);
            let base = source.parent().unwrap_or(crate_dir);
            let targets = from_file
                .iter()
                .map(|reference| base.join(reference))
                .chain(from_crate.iter().map(|reference| crate_dir.join(reference)));

            for joined in targets {
                let target = repo::resolve(&joined);
                problems.extend(reach_problem(graph, name, &relative, &target));

                if let Some(inside) = repo::relative(&target) {
                    references
                        .entry(inside.display().to_string())
                        .or_default()
                        .push(name.clone());
                }
            }
        }
    }

    references
}

#[cfg(test)]
mod tests {
    use super::lacks_purpose;

    #[test]
    fn crate_root_needs_a_leading_purpose_comment() {
        assert!(!lacks_purpose("//! Window manager.\n\nfn main() {}\n"));
        assert!(lacks_purpose("\nfn main() {}\n"));
        assert!(lacks_purpose("// plain comment\n//! later\n"));
        assert!(!lacks_purpose("#![forbid(unsafe_code)]\n//! Client.\n"));
    }
}
