//! Explicit host preconditions for tests and journeys.
//!
//! A case that needs something the host may lack (a GPU feature, PipeWire, a device)
//! asks [`needs`] before it does anything else and returns when it answers `false`:
//!
//! ```text
//! if !stilra_test::needs("seek_placement", "udmabuf", check::openable("/dev/udmabuf")) {
//!     return;
//! }
//! ```
//!
//! An unmet precondition is recorded as SKIPPED, never as a pass: one
//! `journey-skip: <case>: needs <capability>: <reason>` line on stderr and, when
//! `STILRA_JOURNEY_SKIPS` names a file, one JSON line appended to it. CI summaries
//! count those lines separately (`stilra-dev journey-skips`).
//!
//! Under CI (`CI` set) a precondition the CI image is declared to provide
//! ([`CI_PROVIDES`], or the comma list in `STILRA_CI_PROVIDES`) must hold: its skip
//! panics instead, so a broken image cannot hide behind skips.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

/// Line prefix of a recorded skip, parsed by the CI summary.
pub const SKIP_MARK: &str = "journey-skip:";

/// Capabilities the CI image provides: their skip fails under CI.
pub const CI_PROVIDES: &[&str] = &[
    "vulkan",
    "dbus-daemon",
    "udmabuf",
    "render-node",
    "xwayland",
    "trusted-bsdtar",
];

/// Result of a precondition check: `Err` carries why the host lacks it.
pub type Check = Result<(), String>;

/// Whether `capability` holds on this host. Records a skip and returns `false`
/// when it does not; panics instead when CI is declared to provide it.
pub fn needs(case: &str, capability: &str, check: Check) -> bool {
    let Err(reason) = check else {
        return true;
    };

    let ci = std::env::var("CI").is_ok_and(|value| !matches!(value.as_str(), "" | "0" | "false"));
    let declared = std::env::var("STILRA_CI_PROVIDES").ok();

    assert!(
        !must_hold(ci, declared.as_deref(), capability),
        "{case}: CI provides {capability} but the host lacks it: {reason}"
    );

    eprintln!("{}", line(case, capability, &reason));

    if let Some(path) = std::env::var_os("STILRA_JOURNEY_SKIPS") {
        let json = json(case, capability, &reason);

        record_skip(Path::new(&path), &json)
            .unwrap_or_else(|e| panic!("{case}: write skip evidence {path:?}: {e}"));
    }
    false
}

fn record_skip(path: &Path, json: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(format!("{json}\n").as_bytes())
}

fn must_hold(ci: bool, declared: Option<&str>, capability: &str) -> bool {
    ci && match declared {
        Some(list) => list.split(',').any(|item| item.trim() == capability),
        None => CI_PROVIDES.contains(&capability),
    }
}

fn line(case: &str, capability: &str, reason: &str) -> String {
    format!("{SKIP_MARK} {case}: needs {capability}: {reason}")
}

fn json(case: &str, capability: &str, reason: &str) -> String {
    format!(
        "{{\"case\":{},\"capability\":{},\"reason\":{}}}",
        quote(case),
        quote(capability),
        quote(reason)
    )
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");

    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }

    out.push('"');
    out
}

/// Ready-made checks for [`needs`].
pub mod check {
    use super::{Check, Path};

    /// `Ok` when `path` opens for reading and writing, as a device node must.
    pub fn openable(path: impl AsRef<Path>) -> Check {
        let path = path.as_ref();

        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map(drop)
            .map_err(|error| format!("{} does not open: {error}", path.display()))
    }

    /// `Ok` when `path` exists.
    pub fn exists(path: impl AsRef<Path>) -> Check {
        let path = path.as_ref();

        path.exists()
            .then_some(())
            .ok_or_else(|| format!("no {}", path.display()))
    }

    /// `Ok` when `program` is an executable file on `PATH`.
    pub fn program(program: &str) -> Check {
        let found = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join(program).is_file())
        });

        found
            .then_some(())
            .ok_or_else(|| format!("no {program} on PATH"))
    }

    /// `Ok` when `value` is `Some`; otherwise `reason`.
    pub fn some<T>(value: &Option<T>, reason: &str) -> Check {
        value
            .is_some()
            .then_some(())
            .ok_or_else(|| reason.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn met_precondition_runs_the_case() {
        assert!(needs("case", "vulkan", Ok(())));
    }

    #[test]
    fn unmet_precondition_outside_ci_skips() {
        assert!(!must_hold(false, None, "vulkan"));
        assert!(!must_hold(false, Some("vulkan"), "vulkan"));
    }

    #[test]
    fn ci_fails_only_declared_capabilities() {
        assert!(must_hold(true, None, "vulkan"));
        assert!(!must_hold(true, None, "pipewire"));
        assert!(must_hold(true, Some("pipewire, vulkan"), "pipewire"));
        assert!(!must_hold(true, Some("pipewire"), "vulkan"));
    }

    #[test]
    fn skip_lines_are_parseable() {
        assert_eq!(
            line("a", "pipewire", "no socket"),
            "journey-skip: a: needs pipewire: no socket"
        );
        assert_eq!(
            json("a", "p\"w", "x\ny"),
            r#"{"case":"a","capability":"p\"w","reason":"x\ny"}"#
        );
    }

    #[test]
    fn checks_report_the_missing_thing() {
        assert!(
            check::exists("/definitely/not/here")
                .unwrap_err()
                .contains("no /definitely")
        );
        assert!(check::program("definitely-not-a-program").is_err());
        assert!(check::some(&None::<u8>, "why").is_err());
        assert!(check::exists("/").is_ok());
    }
}

#[test]
fn skip_write_failure_reaches_caller() {
    assert!(record_skip(Path::new("/"), "line").is_err());
    assert!(record_skip(Path::new("/dev/full"), "line").is_err());
}
