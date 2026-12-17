//! Content-addressed test result cache for `test-crates`: a test binary whose inputs are
//! byte-identical to an earlier passing run is skipped.
//!
//! Key = sha256 over the binary, its package's non-Rust files, the inputs its package declares,
//! the `STILRA_*` environment and `PATH`, the toolchain and the test filter. Only passes are stored (the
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
    let flag = |key: &str| matches!(table.get(key), Some(toml::Value::Bool(true)));

    Some(Declared {
        unit: flag("unit"),
        integration: flag("integration"),
        inputs: table
            .list("inputs")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
    })
}

/// The binaries of a nextest list with the tests the filters select.
pub fn binaries(list: &Json) -> Vec<Binary> {
    list.get("rust-suites")
        .fields()
        .iter()
        .map(|(id, suite)| Binary {
            id: id.clone(),
            package: suite.get("package-name").as_str().unwrap_or("").into(),
            path: suite.get("binary-path").as_str().unwrap_or("").into(),
            kind: suite.get("kind").as_str().unwrap_or("").into(),
            tests: suite
                .get("testcases")
                .fields()
                .iter()
                .filter(|(_, case)| {
                    case.get("filter-match").get("status").as_str() == Some("matches")
                })
                .map(|(name, _)| name.clone())
                .collect(),
        })
        .collect()
}

/// Cacheable: declared by its package, with tests, and none marked flaky.
pub fn eligible(binary: &Binary, declared: Option<&Declared>) -> bool {
    let Some(declared) = declared else {
        return false;
    };
    let allowed = if binary.kind == "test" {
        declared.integration
    } else {
        declared.unit
    };

    allowed
        && !binary.tests.is_empty()
        && !binary
            .tests
            .iter()
            .any(|t| t.to_ascii_lowercase().contains("flaky"))
}

/// Feed `label` and `bytes` so that adjacent parts cannot run together.
fn part(digest: &mut Sha256, label: &str, bytes: &[u8]) {
    digest.update(format!("{label}\0{}\0", bytes.len()).as_bytes());
    digest.update(bytes);
}

/// Content hash of a file, remembered by path, size and mtime so big binaries hash once.
fn file_hash(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let info = std::fs::metadata(path).ok()?;
    let stamp = format!(
        "{}\0{}\0{}.{}",
        path.display(),
        info.len(),
        info.mtime(),
        info.mtime_nsec()
    );
    let memo = entry(&format!(
        "memo-{}",
        crate::common::sha256::sha256(stamp.as_bytes())
    ));

    if let Ok(text) = std::fs::read_to_string(&memo) {
        return Some(text.trim().to_string());
    }

    let hash = crate::common::sha256::sha256(&std::fs::read(path).ok()?);
    let _ = std::fs::create_dir_all(memo.parent()?);
    let _ = std::fs::write(&memo, &hash);

    Some(hash)
}

/// Every file below `path` (a file itself counts), sorted, skipping `target` directories.
fn files_below(path: &Path, out: &mut Vec<PathBuf>) {
    let Ok(info) = std::fs::metadata(path) else {
        return;
    };

    if info.is_file() {
        out.push(path.to_path_buf());
    } else if let Ok(entries) = std::fs::read_dir(path) {
        let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        names.sort();
        names
            .iter()
            .filter(|p| {
                p.file_name()
                    .is_none_or(|n| n != "target" && n != ".target")
            })
            .for_each(|p| files_below(p, out));
    }
}

/// Path and content of the files below each of `roots` (repo-relative or absolute), with an
/// optional filter. A missing path hashes as missing, so creating it changes the key.
fn hash_tree(digest: &mut Sha256, roots: &[PathBuf], skip_rust: bool) {
    for root in roots {
        let mut files = Vec::new();

        // `dir/*` means the files directly in `dir` (the prebuilt binaries), not its subtrees.
        if let Some(dir) = root.to_str().and_then(|r| r.strip_suffix("/*")) {
            let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            names.sort();
            files = names;
        } else {
            files_below(root, &mut files);
        }

        if files.is_empty() {
            part(digest, "missing", root.to_string_lossy().as_bytes());
        }

        for file in files
            .iter()
            .filter(|f| !(skip_rust && f.extension().is_some_and(|e| e == "rs")))
        {
            let name = file.strip_prefix(repo::root()).unwrap_or(file);
            part(digest, "path", name.to_string_lossy().as_bytes());
            part(
                digest,
                "data",
                file_hash(file).unwrap_or_default().as_bytes(),
            );
        }
    }
}

/// The key of one binary under `context` (filters, profile, toolchain, environment).
pub fn key(
    binary: &Binary,
    declared: &Declared,
    package_dir: &Path,
    context: &str,
) -> Option<String> {
    let mut digest = Sha256::default();
    part(&mut digest, "binary", binary.id.as_bytes());
    part(&mut digest, "exe", file_hash(&binary.path)?.as_bytes());
    part(&mut digest, "context", context.as_bytes());
    // Non-Rust package files (fixtures, data) are runtime inputs; Rust sources are in the binary.
    hash_tree(&mut digest, &[package_dir.to_path_buf()], true);
    let inputs: Vec<PathBuf> = declared
        .inputs
        .iter()
        .map(|p| repo::root().join(p))
        .collect();
    hash_tree(&mut digest, &inputs, false);

    Some(digest.hex())
}

/// What every key shares: the filter arguments, the `STILRA_*` environment and `PATH` and the toolchain.
pub fn context(arguments: &[String], toolchain: &str) -> String {
    let mut environment: Vec<String> = std::env::vars()
        .filter(|(k, _)| k.starts_with("STILRA_") || k == "PATH")
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    environment.sort();

    format!(
        "{}\n{}\n{toolchain}",
        arguments.join("\u{1f}"),
        environment.join("\u{1f}")
    )
}

fn entry(key: &str) -> PathBuf {
    repo::root().join(".target/test-cache").join(key)
}

/// The recorded duration (ms) of an earlier passing run, if any.
pub fn lookup(key: &str) -> Option<u64> {
    std::fs::read_to_string(entry(key))
        .ok()?
        .strip_prefix("pass ")?
        .trim()
        .parse()
        .ok()
}

/// Record a pass. Written through a rename so a concurrent reader never sees half an entry.
pub fn store(key: &str, millis: u64) {
    let path = entry(key);
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let temp = path.with_extension(format!("tmp{}", std::process::id()));

    if std::fs::write(&temp, format!("pass {millis}\n")).is_ok() {
        let _ = std::fs::rename(&temp, &path);
    }
}

/// Nextest filter excluding `ids`: `not (binary_id(=a) | binary_id(=b))`.
pub fn exclusion(ids: &[&str]) -> String {
    let terms: Vec<String> = ids.iter().map(|id| format!("binary_id(={id})")).collect();

    format!("not ({})", terms.join(" | "))
}

#[cfg(test)]
#[path = "test_cache_tests.rs"]
mod tests;
