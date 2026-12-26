//! Per-case metadata, declared as a `const` beside the case, and the catalog that
//! lists every case of a test binary (input for case selection).
//!
//! List all cases with their metadata (one JSON object per line):
//!
//! ```text
//! STILRA_JOURNEY_CATALOG=$PWD/.target/journey-catalog.jsonl \
//!     cargo nextest run --workspace -E 'test(/(^|::)journey_catalog$/)'
//! ```

use std::{fmt::Write as _, io::Write as _, path::Path};
use stilra_json::quote;

/// How a case drives time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// The compositor's clock only moves when the case or a wait advances it.
    Virtual,
    /// Wall-clock time (performance and cadence cases).
    RealTime,
}

impl Clock {
    fn name(self) -> &'static str {
        match self {
            Self::Virtual => "virtual",
            Self::RealTime => "real-time",
        }
    }
}

/// What a case protects and what selects it.
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    /// Test function name or the suffix of a populated `journey_<name>` module.
    pub name: &'static str,
    /// The failure this case exists to catch, in one sentence.
    pub risk: &'static str,
    /// Behaviour-doc section it protects: `docs/usage/<file>.md#<heading>`; a merged
    /// case that protects several lists them separated by spaces.
    pub doc: &'static str,
    /// Repository paths whose change selects the case (prefixes).
    pub paths: &'static [&'static str],
    pub clock: Clock,
    /// Run only in the full suite, never per merge.
    pub full_suite_only: bool,
    /// The Python journey step this case replaces, while both exist.
    pub replaces: &'static str,
}

impl Meta {
    /// Base for a case block (`..Meta::DEFAULT`): virtual clock, per-merge, no replaced step.
    pub const DEFAULT: Self = Self {
        name: "",
        risk: "",
        doc: "",
        paths: &[],
        clock: Clock::Virtual,
        full_suite_only: false,
        replaces: "",
    };

    fn json(&self) -> String {
        let mut paths = String::new();

        for (index, path) in self.paths.iter().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            let _ = write!(paths, "{comma}{}", quote(path));
        }

        format!(
            "{{\"name\":{},\"risk\":{},\"doc\":{},\"paths\":[{paths}],\"clock\":\"{}\",\
             \"full_suite_only\":{},\"replaces\":{}}}",
            quote(self.name),
            quote(self.risk),
            quote(self.doc),
            self.clock.name(),
            self.full_suite_only,
            quote(self.replaces),
        )
    }

    /// Problems with the metadata, checked against the repository at `root`.
    fn problems(&self, root: &Path) -> Vec<String> {
        let mut problems = Vec::new();

        if self.doc.trim().is_empty() {
            problems.push(format!("{}: a doc section is required", self.name));
        }

        for doc in self.doc.split_whitespace() {
            let (file, heading) = doc.split_once('#').unwrap_or((doc, ""));

            match std::fs::read_to_string(root.join(file)) {
                Ok(text)
                    if text
                        .lines()
                        .any(|line| anchor(line) == Some(heading.into())) => {}
                Ok(_) => problems.push(format!("{}: no heading #{heading} in {file}", self.name)),
                Err(error) => problems.push(format!("{}: doc {file}: {error}", self.name)),
            }
        }

        for path in self.paths {
            if !root.join(path).exists() {
                problems.push(format!("{}: path {path} does not exist", self.name));
            }
        }

        if self.risk.is_empty() || self.paths.is_empty() {
            problems.push(format!("{}: risk and paths are required", self.name));
        }

        problems
    }
}

/// GitHub-style anchor of a Markdown heading line.
fn anchor(line: &str) -> Option<String> {
    let title = line.trim_start_matches('#');

    if title.len() == line.len() || !title.starts_with(' ') {
        return None;
    }

    let slug = title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect();

    Some(slug)
}

/// Body of the `journey_catalog` test that [`catalog!`](crate::catalog) generates:
/// validates every case's metadata and, with `STILRA_JOURNEY_CATALOG` set to a file,
/// appends one JSON line per case to it.
pub fn check(root: &str, cases: &[&Meta]) {
    let root = workspace_root(Path::new(root));
    let problems: Vec<_> = cases.iter().flat_map(|meta| meta.problems(&root)).collect();
    assert!(
        problems.is_empty(),
        "journey metadata:\n{}",
        problems.join("\n")
    );

    if let Some(path) = std::env::var_os("STILRA_JOURNEY_CATALOG") {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("open the journey catalog");
        let lines: String = cases.iter().map(|meta| meta.json() + "\n").collect();
        file.write_all(lines.as_bytes())
            .expect("write the journey catalog");
    }
}

fn compiled_tests() -> String {
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args(["--list", "--format", "terse"])
        .output()
        .expect("list compiled journeys");
    assert!(
        output.status.success(),
        "list compiled journeys: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 test listing")
}

fn listed(listing: &str, module: &str, name: &str) -> bool {
    if name.is_empty() || name == "journey_catalog" {
        return false;
    }

    // libtest omits the binary name. A journey_<name> module can declare
    // one case for several tests (for example its HDR and SDR variants).
    let scope = module.split_once("::").map_or("", |(_, scope)| scope);
    let family = scope
        .rsplit("::")
        .next()
        .and_then(|part| part.strip_prefix("journey_"))
        == Some(name);
    let mut matches = listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .filter(|path| {
            let (parent, test) = path.rsplit_once("::").unwrap_or(("", path));
            parent == scope && test != "journey_catalog" && (family || test == name)
        });
    matches.next().is_some() && (family || matches.next().is_none())
}

#[doc(hidden)]
pub fn check_compiled(package: &str, module: &str, cases: &[&Meta], declarations: &[&str]) {
    static LIST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let listing = LIST.get_or_init(compiled_tests);
    assert_eq!(cases.len(), declarations.len());
    for (case, declaration) in cases.iter().zip(declarations) {
        // A catalog can wrap a child's case locally or list its compiled
        // test directly. Never search unrelated modules by short name.
        if listed(listing, module, case.name) {
            continue;
        }

        let nested = declaration.rsplit_once("::").is_some_and(|(child, _)| {
            let child: String = child.split_whitespace().collect();
            listed(listing, &format!("{module}::{child}"), case.name)
        });
        assert!(
            nested,
            "{package} {module} {declaration}: no compiled journey for {:?}",
            case.name
        );
    }
}

/// The directory holding the workspace `Cargo.lock`, from a package directory.
fn workspace_root(package: &Path) -> std::path::PathBuf {
    package
        .ancestors()
        .find(|dir| dir.join("Cargo.lock").exists())
        .unwrap_or(package)
        .to_path_buf()
}

/// Declares the cases of this test file to the catalog: generates the
/// `journey_catalog` test. Use once per module, naming every case's `Meta`.
#[macro_export]
macro_rules! catalog {
    ($($meta:expr),+ $(,)?) => {
        #[test]
        fn journey_catalog() {
            let cases = &[$(&$meta),+];
            $crate::catalog::check_compiled(
                env!("CARGO_PKG_NAME"), module_path!(), cases, &[$(stringify!($meta)),+],
            );
            $crate::catalog::check(env!("CARGO_MANIFEST_DIR"), cases);
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_follow_github_slugs() {
        assert_eq!(
            anchor("## Selection and view geometry").as_deref(),
            Some("selection-and-view-geometry")
        );
        assert_eq!(anchor("# Seek").as_deref(), Some("seek"));
        assert_eq!(anchor("#not a heading"), None);
        assert_eq!(anchor("text"), None);
    }

    #[test]
    fn json_escapes_quotes_and_controls() {
        assert_eq!(quote("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }
}

#[test]
fn catalog_matches_only_qualified_compiled_cases() {
    let listing = compiled_tests();
    let name = "catalog_matches_only_qualified_compiled_cases";
    assert!(listed(&listing, "pkg::catalog", name));
    assert!(!listed(&listing, "pkg", name));
    for (filter, count) in [(name.to_owned(), 0), (format!("catalog::{name}"), 1)] {
        let selected = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--list", "--exact", &filter])
            .output()
            .unwrap();
        assert!(selected.status.success());
        assert_eq!(
            String::from_utf8(selected.stdout)
                .unwrap()
                .lines()
                .filter(|line| line.ends_with(": test"))
                .count(),
            count
        );
    }

    assert!(!listed(&listing, "pkg::other", name));
    assert!(!listed(&listing, "pkg::catalog", "missing"));
}

#[test]
fn catalog_rejects_empty_selections_and_its_own_test() {
    let listing = "journey_capture::journey_catalog: test\njourney_capture::unrelated: benchmark\nother::capture: test\n";
    assert!(!listed(listing, "pkg::journey_capture", "journey_catalog"));
    assert!(!listed(listing, "pkg::journey_capture", "capture"));
    assert!(!listed(listing, "pkg::journey_capture", "missing"));
    assert!(!listed(listing, "pkg", "capture"));
}

#[test]
fn catalog_accepts_compiled_family_members() {
    let listing = "journey_capture::journey_catalog: test\njourney_capture::hdr: test\njourney_capture::sdr: test\n";
    assert!(listed(listing, "pkg::journey_capture", "capture"));
    assert!(!listed(listing, "pkg::journey_capture", "cap"));
    assert!(!listed(listing, "pkg::journey_capture", "missing"));
}

#[test]
fn nested_catalog_requires_the_declared_module() {
    let case = Meta {
        name: "anchors_follow_github_slugs",
        ..Meta::DEFAULT
    };
    check_compiled("pkg", module_path!(), &[&case], &["tests::META"]);
    let wrapper = Meta {
        name: "nested_catalog_requires_the_declared_module",
        ..Meta::DEFAULT
    };
    check_compiled("pkg", module_path!(), &[&wrapper], &["tests::WRAPPED"]);
    for declaration in ["META", "wrong::META"] {
        assert!(
            std::panic::catch_unwind(|| check_compiled(
                "pkg",
                module_path!(),
                &[&case],
                &[declaration]
            ))
            .is_err()
        );
    }
}

#[test]
#[should_panic(expected = "no compiled journey for \"nonexistent\"")]
fn catalog_rejects_nonexistent_compiled_case() {
    let absent = Meta {
        name: "nonexistent",
        ..Meta::DEFAULT
    };
    check_compiled("pkg", module_path!(), &[&absent], &["tests::ABSENT"]);
}
