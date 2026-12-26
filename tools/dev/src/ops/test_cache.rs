//! Content-addressed test result cache for `test-crates`: a test binary whose inputs are
//! byte-identical to an earlier passing run is skipped.
//!
//! Hash the test binary, runtime inputs, the sandbox environment and the invocation. Only passes are stored (the
//! entry is the run's duration), never failures, and never a binary with a `flaky` test.
//! A package opts in with `[package.metadata.stilra-test-cache]`: `unit = true` caches its lib
//! and bin test binaries, `integration = true` its `tests/` binaries, and `inputs = [paths]`
//! lists the repo-relative files or directories (`dir/*`: only the files directly in it) the tests read at run time outside the binary
//! (hashed into the key). No table means no caching. Entries live in `.target/test-cache/`.

use crate::common::json::Json;
use crate::common::sha256::Sha256;
use crate::common::{repo, toml};
use std::path::{Path, PathBuf};

/// What a package declares about its tests' runtime inputs.
#[derive(Debug, Default, PartialEq)]
pub struct Declared {
    pub unit: bool,
    pub integration: bool,
    pub inputs: Vec<String>,
}

/// A test binary as `cargo nextest list --message-format json` reports it.
#[derive(Debug, PartialEq)]
pub struct Binary {
    pub id: String,
    pub package: String,
    pub path: PathBuf,
    /// `lib`, `bin`, `test`, ...
    pub kind: String,
    pub tests: Vec<String>,
}

/// The `stilra-test-cache` table of a manifest's text; `None` when absent or unparsable.
pub fn declared(manifest: &str) -> Option<Declared> {
    // Only this table is parsed: the TOML subset of `common::toml` has no dotted keys, which the
    // rest of a manifest uses (`name.workspace = true`).
    const HEADER: &str = "[package.metadata.stilra-test-cache]";
    let start = manifest.find(HEADER)?;
    let body = &manifest[start + HEADER.len()..];
    let end = body.find("\n[").unwrap_or(body.len());
    let table = toml::parse(&body[..end]).ok()?;
    let flag = |key| match table.get(key) {
        Some(toml::Value::Bool(flag)) => Some(*flag),
        None => Some(false),
        Some(_) => None,
    };
    let inputs = match table.get("inputs") {
        None => Vec::new(),
        Some(toml::Value::Arr(entries)) => entries
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .filter(|path| !path.is_empty())
                    .map(str::to_string)
            })
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };

    Some(Declared {
        unit: flag("unit")?,
        integration: flag("integration")?,
        inputs,
    })
}

/// Validate the complete inventory before any suite can be skipped.
pub fn binaries(list: &Json) -> Option<Vec<Binary>> {
    let count = list.get("test-count").as_f64()?;
    let Json::Obj(suites) = list.get("rust-suites") else {
        return None;
    };

    let mut ids = std::collections::BTreeSet::new();
    let mut listed = 0;
    let mut binaries = Vec::new();

    for (id, suite) in suites {
        if id.is_empty() || !ids.insert(id) {
            return None;
        }

        let package = required(suite, "package-name")?;
        let path = PathBuf::from(required(suite, "binary-path")?);
        let kind = required(suite, "kind")?;
        if !path.is_absolute() {
            return None;
        }

        let cases = suite.get("testcases");
        let tests = match (suite.get("status").as_str(), cases) {
            (Some("skipped"), Json::Null) => continue,
            (Some("skipped"), Json::Obj(cases)) if cases.is_empty() => continue,
            (Some("listed"), Json::Obj(cases)) => {
                listed += cases.len();
                matching_tests(cases)?
            }
            _ => return None,
        };

        binaries.push(Binary {
            id: id.clone(),
            package,
            path,
            kind,
            tests,
        });
    }

    (listed as f64 == count).then_some(binaries)
}

fn required(suite: &Json, key: &str) -> Option<String> {
    suite
        .get(key)
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn matching_tests(cases: &[(String, Json)]) -> Option<Vec<String>> {
    let mut names = std::collections::BTreeSet::new();
    let mut tests = Vec::new();
    for (name, case) in cases {
        if name.is_empty() || !names.insert(name) {
            return None;
        }

        match case.get("filter-match").get("status").as_str() {
            Some("matches") => tests.push(name.clone()),
            Some("mismatch") => {}
            _ => return None,
        }
    }
    Some(tests)
}

/// Cacheable: declared by its package, with tests, and none marked flaky.
pub fn eligible(binary: &Binary, declared: Option<&Declared>) -> bool {
    let Some(declared) = declared else {
        return false;
    };

    let allowed = match binary.kind.as_str() {
        "test" => declared.integration,
        "bin" | "lib" => declared.unit,
        _ => false,
    };

    allowed
        && !binary.tests.is_empty()
        && !binary
            .tests
            .iter()
            .any(|t| t.to_ascii_lowercase().contains("flaky"))
}

/// Feed `label` and `bytes` so that adjacent parts cannot run together.
pub(super) fn part(digest: &mut Sha256, label: &str, bytes: &[u8]) {
    digest.update(format!("{label}\0{}\0", bytes.len()).as_bytes());
    digest.update(bytes);
}

fn file_hash(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let before = file.metadata().ok()?;
    if !before.is_file() {
        return None;
    }

    let mut bytes = file.take(before.len().saturating_add(1));
    let mut digest = Sha256::default();
    let mut block = [0; 32 * 1024];
    loop {
        let count = bytes.read(&mut block).ok()?;
        if count == 0 {
            break;
        }

        digest.update(&block[..count]);
    }

    let stamp = super::cache_files::stamp;
    (stamp(&before) == stamp(&bytes.into_inner().metadata().ok()?)
        && stamp(&before) == stamp(&std::fs::metadata(path).ok()?))
    .then(|| digest.hex())
}

/// Visit existing input files. Directory symlinks invalidate a key rather than following a cycle.
fn files_below(path: &Path, out: &mut Vec<PathBuf>, recursive: bool) -> std::io::Result<()> {
    let entry = std::fs::symlink_metadata(path)?;
    if entry.is_file() || (entry.is_symlink() && std::fs::metadata(path)?.is_file()) {
        out.push(path.to_path_buf());
    } else if entry.is_dir() {
        for child in std::fs::read_dir(path)? {
            let child = child?;
            let name = child.file_name();
            if name == "target" || name == ".target" || (!recursive && child.file_type()?.is_dir())
            {
                continue;
            }

            files_below(&child.path(), out, recursive)?;
        }
    } else {
        return Err(std::io::Error::other("unsupported test cache input"));
    }
    Ok(())
}

fn input_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let wildcard = root.to_str().and_then(|path| path.strip_suffix("/*"));
    let path = wildcard.map_or(root, Path::new);
    match std::fs::symlink_metadata(path) {
        Ok(_) => files_below(path, &mut files, wildcard.is_none())?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    files.sort_unstable();
    Ok(files)
}

/// Hash optional roots, their names and all their readable files.
fn hash_tree(digest: &mut Sha256, roots: &[PathBuf], skip_rust: bool) -> Option<()> {
    for root in roots {
        let files = input_files(root).ok()?;
        if files.is_empty() {
            part(digest, "missing", root.as_os_str().as_encoded_bytes());
        }

        for file in files
            .iter()
            .filter(|f| !(skip_rust && f.extension().is_some_and(|e| e == "rs")))
        {
            let name = file.strip_prefix(repo::root()).unwrap_or(file);
            part(digest, "path", name.as_os_str().as_encoded_bytes());
            part(digest, "data", file_hash(file)?.as_bytes());
        }
    }
    Some(())
}

/// The key of one binary under `context` (filters, profile, toolchain, environment).
pub fn key(
    binary: &Binary,
    declared: &Declared,
    package_dir: &Path,
    runtime: &[PathBuf],
    context: &str,
) -> Option<String> {
    let mut digest = Sha256::default();
    part(&mut digest, "schema", b"3");
    part(&mut digest, "binary", binary.id.as_bytes());
    part(&mut digest, "exe", file_hash(&binary.path)?.as_bytes());
    part(&mut digest, "context", context.as_bytes());
    for test in &binary.tests {
        part(&mut digest, "case", test.as_bytes());
    }

    for file in runtime {
        part(
            &mut digest,
            "runtime-path",
            file.as_os_str().as_encoded_bytes(),
        );
        part(&mut digest, "runtime-bytes", file_hash(file)?.as_bytes());
    }

    // Non-Rust package files (fixtures, data) are runtime inputs; Rust sources are in the binary.
    hash_tree(&mut digest, &[package_dir.to_path_buf()], true)?;
    let inputs: Vec<PathBuf> = declared
        .inputs
        .iter()
        .map(|p| repo::root().join(p))
        .collect();
    hash_tree(&mut digest, &inputs, false)?;

    Some(digest.hex())
}

fn entry(key: &str) -> PathBuf {
    repo::root().join(".target/test-cache").join(key)
}

/// The recorded duration (ms) of an earlier passing run, if any.
pub fn lookup(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string(entry(key)).ok()?;
    let (stored_key, millis) = text
        .strip_prefix("pass ")?
        .strip_suffix('\n')?
        .split_once(' ')?;
    (stored_key == key).then(|| millis.parse().ok()).flatten()
}

/// Record a pass. Written through a rename so a concurrent reader never sees half an entry.
pub fn store(key: &str, millis: u64) {
    let path = entry(key);
    let bytes = format!("pass {key} {millis}\n");
    if let Err(error) = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))
        .and_then(|()| crate::common::persist::write(&path, bytes.as_bytes()))
    {
        eprintln!("{}: could not record test pass: {error}", path.display());
    }
}

/// Nextest filter excluding `ids`: `not (binary_id(=a) | binary_id(=b))`.
pub fn exclusion(ids: &[&str]) -> String {
    let terms: Vec<String> = ids.iter().map(|id| format!("binary_id(={id})")).collect();

    format!("not ({})", terms.join(" | "))
}

#[cfg(test)]
mod tests;
