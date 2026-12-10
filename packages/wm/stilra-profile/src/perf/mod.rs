//! Opt-in perf recording and offline callchain decoding (perf.py): tool invocation, ELF build-id
//! checks and the legacy flat summary.

mod capture;
mod decode;
mod parse;
mod run;

#[expect(
    unused_imports,
    reason = "the capture side records with it once it is ported"
)]
pub use capture::Perf;
pub use decode::{Frame, Sample, decode};
pub use parse::address as parse_address;
pub use run::{command, exit_code, os_error};

use crate::json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const CPU_HZ: u32 = 997;
pub const CPU_EVENT: &str = "software/cpu-clock/u";
/// `(source, data file)` in Python `EVENTS` order.
pub const EVENTS: [(&str, &str); 2] = [("cpu", "perf.data"), ("off_cpu", "perf-offcpu.data")];
pub const SYNTHETIC_OFFCPU_TIME: i128 = ((1i128 << 32) - 1) << 32;
const TIMEOUT: Duration = Duration::from_secs(60);

/// Data file of one `EVENTS` source.
pub fn data_file(source: &str) -> &'static str {
    EVENTS
        .iter()
        .find(|(name, _)| *name == source)
        .map_or("perf.data", |(_, file)| file)
}

/// Record flags of one `EVENTS` source.
pub fn record_flags(source: &str) -> Vec<String> {
    let hz = CPU_HZ.to_string();

    let flags: &[&str] = if source == "cpu" {
        &[
            "-e",
            CPU_EVENT,
            "-F",
            &hz,
            "--user-callchains",
            "--call-graph",
            "dwarf,8192",
        ]
    } else {
        &[
            "-e",
            "software/dummy/u",
            "--off-cpu",
            "--off-cpu-thresh",
            "0",
        ]
    };

    flags.iter().map(|flag| (*flag).to_owned()).collect()
}

/// Python `tool_env()` additions to the inherited environment.
pub fn tool_env(command: &mut Command) {
    command
        .env("LC_ALL", "C")
        .env("DEBUGINFOD_URLS", "")
        .env("PERF_CONFIG", "/dev/null");
}

/// Python `shutil.which(name)`.
pub fn which(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| {
            candidate
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// Python `str.splitlines()`.
pub fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();

    while let Some((index, char)) = chars.next() {
        let breaks = matches!(
            char,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );

        if breaks {
            lines.push(&text[start..index]);
            let mut next = index + char.len_utf8();

            if char == '\r' && chars.peek().is_some_and(|(_, follow)| *follow == '\n') {
                chars.next();
                next += 1;
            }

            start = next;
        }
    }

    if start < text.len() {
        lines.push(&text[start..]);
    }

    lines
}

/// Python `elf_id(path)`: the GNU build-id `readelf -n` reports.
pub fn elf_id(path: &Path) -> Option<String> {
    let result = command(
        &[OsStr::new("readelf"), OsStr::new("-n"), path.as_os_str()],
        None,
    );
    let found = parse::elf_id(&result.stdout);

    if result.returncode == 0 { found } else { None }
}

/// Python `checked_debug`: a version-matched split object and the rejected candidates.
pub fn checked_debug(build_id: &str, roots: &[PathBuf]) -> (Option<PathBuf>, Vec<String>) {
    let (head, tail) = build_id.split_at(build_id.len().min(2));
    let relative = Path::new(".build-id")
        .join(head)
        .join(format!("{tail}.debug"));
    let mut rejected = Vec::new();

    for root in roots {
        let candidate = root.join(&relative);

        if candidate.is_file() {
            if elf_id(&candidate).as_deref() == Some(build_id) {
                let resolved = std::fs::canonicalize(&candidate).unwrap_or(candidate);
                return (Some(resolved), rejected);
            }

            rejected.push(candidate.to_string_lossy().into_owned());
        }
    }

    (None, rejected)
}

/// Directories of `NIX_DEBUG_INFO_DIRS` (then `extra` variables), then the system debug roots.
pub fn debug_roots(extra: &[&str]) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    for name in std::iter::once("NIX_DEBUG_INFO_DIRS").chain(extra.iter().copied()) {
        let value = std::env::var(name).unwrap_or_default();
        roots.extend(
            value
                .split(':')
                .filter(|part| !part.is_empty())
                .map(PathBuf::from),
        );
    }

    roots.push(PathBuf::from("/run/current-system/sw/lib/debug"));
    roots.push(PathBuf::from("/usr/lib/debug"));

    roots
}

fn read_text(path: &Path) -> String {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// report.json `hot_functions`: the legacy flat summary when rebuilding older recordings.
pub fn hot_functions(directory: &Path) -> Value {
    let cached = directory.join("perf-hot.txt");
    let data = directory.join("perf.data");

    if !cached.exists() && data.exists() && !directory.join("perf-status.json").exists() {
        let mut argv: Vec<&OsStr> = ["perf", "report", "--stdio", "--no-children", "-g", "none"]
            .into_iter()
            .chain(["--percent-limit", "1", "--sort", "dso,symbol", "-i"])
            .map(OsStr::new)
            .collect();
        argv.push(data.as_os_str());
        let result = command(&argv, None);
        let rows: Vec<&str> = splitlines(&result.stdout)
            .into_iter()
            .filter(|line| line.contains('%') && !line.starts_with('#'))
            .map(str::trim)
            .take(15)
            .collect();

        if result.returncode == 0 && !rows.is_empty() {
            let _ = std::fs::write(&cached, rows.join("\n") + "\n");
        }
    }

    if !cached.exists() {
        return Value::List(Vec::new());
    }

    Value::List(
        splitlines(&read_text(&cached))
            .into_iter()
            .map(Value::from)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(splitlines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
        assert_eq!(splitlines("a\n"), ["a"]);
        assert!(splitlines("").is_empty());
    }
}
