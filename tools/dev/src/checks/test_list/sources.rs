//! Every test function in the sources must be in the list.

use super::Test;
use crate::common::cargo;
use crate::common::rustlex::{Kind, Token, lex};
use crate::common::{Result, git, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What a source file says about tests.
#[derive(Default, Debug, PartialEq)]
struct Source {
    /// The test functions: the modules inside the file, then the function.
    functions: Vec<Vec<String>>,
    /// `#[path = "FILE"] mod NAME;` as `(FILE, NAME)`.
    renamed: Vec<(String, String)>,
}

fn parse(text: &str) -> Source {
    let tokens: Vec<Token> = lex(text)
        .into_iter()
        .filter(|token| !matches!(token.kind, Kind::Doc | Kind::Cmt))
        .collect();
    let word = |at: usize| tokens.get(at).map_or("", |token| token.value.as_str());
    let mut source = Source::default();
    // The open modules with the depth of their braces.
    let mut modules: Vec<(String, usize)> = Vec::new();
    let mut other_place = None;
    let (mut depth, mut marked) = (0, false);
    let mut at = 0;

    while at < tokens.len() {
        match word(at) {
            "#" if word(at + 1) == "[" => {
                let end = closing(&tokens, at + 1);
                marked |= is_test(&tokens[at + 2..end]);

                if word(at + 2) == "path" {
                    other_place = Some(word(at + 4).trim_matches('"').to_owned());
                }

                at = end;
            }
            // A macro's callers name its tests.
            "macro_rules" => at = closing(&tokens, at + 3),
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                modules.pop_if(|(_, open)| *open > depth);
            }
            "mod" if word(at + 2) == "{" => modules.push((word(at + 1).into(), depth + 1)),
            "mod" => {
                if let Some(file) = other_place.take() {
                    source.renamed.push((file, word(at + 1).to_owned()));
                }
            }
            "fn" => {
                if std::mem::take(&mut marked) {
                    let outer = modules.iter().map(|(name, _)| name.clone());
                    source
                        .functions
                        .push(outer.chain([word(at + 1).to_owned()]).collect());
                }
            }
            _ => {}
        }

        at += 1;
    }

    source
}

/// Index of the bracket that closes the one at `open`.
fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0;

    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token.value.as_str() {
            "[" | "(" | "{" => depth += 1,
            "]" | ")" | "}" => depth -= 1,
            _ => {}
        }

        if depth == 0 {
            return at;
        }
    }

    tokens.len() - 1
}

/// `test` or a path that ends in it, such as `stilra_unit::test`, with or without arguments.
fn is_test(attribute: &[Token]) -> bool {
    let path: Vec<&str> = attribute
        .iter()
        .map(|token| token.value.as_str())
        .take_while(|word| *word != "(")
        .collect();

    path.last() == Some(&"test") && !path.contains(&"=") && !path.contains(&",")
}

/// The module path that a file's place gives it, from the root of the repository:
/// `a/src/state/scaled/mod.rs` is `a`, `src`, `state`, `scaled`.
fn modules(file: &str) -> Vec<String> {
    let path = file.strip_suffix(".rs").unwrap_or(file);
    let path = path.strip_suffix("/mod").unwrap_or(path);

    path.split('/').map(str::to_owned).collect()
}

/// A module that its parent takes from another place with `#[path]`.
struct Renamed {
    place: Vec<String>,
    parent: Vec<String>,
    name: String,
}

impl Renamed {
    fn new(parent: &str, (file, name): (String, String)) -> Self {
        let directory = Path::new(parent).parent().unwrap_or(Path::new(""));
        let place = repo::normalize(&directory.join(file));

        Self {
            place: modules(&place.to_string_lossy()),
            parent: modules(parent),
            name,
        }
    }
}

/// Every module path of a file: by its place, and by each `#[path]` above it.
fn module_paths(place: Vec<String>, renamed: &[Renamed]) -> Vec<Vec<String>> {
    let mut paths = vec![place];
    let mut at = 0;

    while at < paths.len() {
        for rename in renamed {
            let Some(below) = paths[at].strip_prefix(rename.place.as_slice()) else {
                continue;
            };
            let mut path = rename.parent.clone();
            path.push(rename.name.clone());
            path.extend(below.iter().cloned());

            // perf-ok: a file has a handful of paths
            if !paths.contains(&path) {
                paths.push(path);
            }
        }

        at += 1;
    }

    paths
}

/// Whether `names` has the test. The names of a program start at its root, somewhere in `path`.
fn listed(names: &BTreeSet<&str>, path: &[String], function: &[String]) -> bool {
    let whole = [path, function].concat();

    (0..=path.len()).any(|from| names.contains(whole[from..].join("::").as_str()))
}

/// The directory and name of every package in the workspace.
fn packages() -> Result<Vec<(String, String)>> {
    Ok(cargo::packages()?
        .into_iter()
        .filter_map(|package| {
            let directory = repo::relative(package.directory())?.to_str()?.to_owned();
            Some((directory + "/", package.name))
        })
        .collect())
}

pub fn check(tests: &[Test]) -> Result<Vec<String>> {
    let packages = packages()?;
    let mut names: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

    for test in tests {
        names.entry(&test.package).or_default().insert(&test.name);
    }

    let mut renamed = Vec::new();
    let mut functions = Vec::new();

    for file in git::working_files(&["packages", "libs", "tools"])? {
        // A file outside every package belongs to a workspace of its own.
        let package = packages
            .iter()
            .filter(|(directory, _)| file.starts_with(directory.as_str()))
            .max_by_key(|(directory, _)| directory.len());
        let Some((_, package)) = package.filter(|_| file.ends_with(".rs")) else {
            continue;
        };
        let text = std::fs::read_to_string(repo::root().join(&file))
            .map_err(|e| format!("{file}: {e}"))?;
        let source = parse(&text);
        renamed.extend(source.renamed.into_iter().map(|r| Renamed::new(&file, r)));

        if !source.functions.is_empty() {
            functions.push((file, package, source.functions));
        }
    }

    let mut found = Vec::new();
    let none = BTreeSet::new();

    for (file, package, functions) in functions {
        let names = names.get(package.as_str()).unwrap_or(&none);
        let paths = module_paths(modules(&file), &renamed);

        for function in functions {
            if !paths.iter().any(|path| listed(names, path, &function)) {
                let function = function.join("::");
                found.push(format!("{file}: `{function}` is in no test program"));
            }
        }
    }

    Ok(found)
}

#[cfg(test)]
mod tests;
