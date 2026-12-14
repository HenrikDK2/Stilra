//! Offline `perf script` callchain decoding against a private symbol tree (perf.py `decode`).

use super::{
    CPU_EVENT, checked_debug, command, data_file, debug_roots, elf_id, parse, splitlines, which,
};

use crate::json::{Dict, Value};
use crate::obj;
use crate::perf_symbols::resolve_split;
use crate::report::progress::{Scope, Stage};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// One physical (or, after split-DWARF resolution, inline) frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub ip: String,
    pub function: String,
    pub dso: String,
    /// File offset in `dso`; consumed by [`resolve_split`].
    pub offset: Option<i128>,
    pub inline: bool,
}

impl Frame {
    /// The JSON frame after `resolve_split` popped the offset.
    pub fn to_value(&self) -> Value {
        obj! {
            "ip" => &self.ip,
            "function" => &self.function,
            "dso" => &self.dso,
            "inline" => self.inline,
        }
    }
}

/// One decoded sample, callchain leaf first.
#[derive(Clone, Debug)]
pub struct Sample {
    pub name: String,
    pub pid: i64,
    pub tid: i64,
    pub timestamp_ns: i128,
    pub period_ns: i128,
    pub event: String,
    pub leaf_first: Vec<Frame>,
}

/// Python `samples(lines, aliases)`.
pub fn samples<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    aliases: &HashSet<String>,
) -> Vec<Sample> {
    let mut rows = Vec::new();
    let mut sample: Option<Sample> = None;

    for line in lines {
        if let Some(header) = parse::header(line) {
            rows.extend(sample.take());
            sample = Some(Sample {
                name: header.name.to_owned(),
                pid: header.pid,
                tid: header.tid,
                timestamp_ns: header.seconds * 1_000_000_000 + header.nanos,
                period_ns: header.period,
                event: header.event.to_owned(),
                leaf_first: Vec::new(),
            });
        } else if line.trim().is_empty() && sample.is_some() {
            rows.extend(sample.take());
        } else if let (Some(row), Some((ip, function, dso))) = (sample.as_mut(), parse::frame(line))
        {
            let (dso, offset) = match parse::dso_offset(dso) {
                Some((dso, offset)) => (dso, Some(offset)),
                None => (dso, None),
            };

            let resolved = aliases.contains(dso) && function != "[unknown]" && function != ip;
            row.leaf_first.push(Frame {
                ip: ip.to_owned(),
                function: if resolved { function } else { "[unknown]" }.to_owned(),
                dso: dso.to_owned(),
                offset,
                inline: false,
            });
        }
    }

    rows.extend(sample);
    rows
}

/// Select one source and count losses, retaining its line index until decode returns.
fn selected_samples<'a>(
    text: &'a str,
    aliases: &HashSet<String>,
    source: &str,
) -> (Vec<&'a str>, usize, Vec<Sample>) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let dropped = lines
        .iter()
        .filter(|line| line.contains("PERF_RECORD_LOST"))
        .count();
    let event = if source == "off_cpu" {
        "offcpu-time"
    } else {
        CPU_EVENT
    };
    let rows = samples(lines.iter().copied(), aliases)
        .into_iter()
        .filter(|sample| sample.event == event)
        .collect();
    (lines, dropped, rows)
}

/// Python `symbol_tree`: link build-id-verified mapped ELFs into `tree`.
fn symbol_tree(
    executable: &Path,
    data: &Path,
    tree: &Path,
    progress: &Scope<'_>,
) -> (Vec<String>, HashSet<String>, HashMap<String, PathBuf>) {
    let argv = [
        executable.as_os_str(),
        OsStr::new("buildid-list"),
        OsStr::new("-i"),
        data.as_os_str(),
    ];
    let result = progress.run(Stage::BuildIds, || command(&argv, None));
    let roots = debug_roots(&[]);
    let mut problems = Vec::new();
    let mut aliases = HashSet::new();
    let mut debug_files = HashMap::new();

    for (index, line) in splitlines(&result.stdout).into_iter().enumerate() {
        let Some((build_id, filename)) = parse::build_id(line) else {
            continue;
        };

        let original = Path::new(filename);
        let dotted = original
            .components()
            .any(|part| part == Component::ParentDir);

        let progress = progress.item(index);
        if progress.run(Stage::MappedElf, || {
            dotted || !original.is_file() || elf_id(original).as_deref() != Some(build_id)
        }) {
            problems.push(format!(
                "missing or mismatched mapped ELF: {filename} ({build_id})"
            ));
            continue;
        }

        let (debug, rejected) = progress.run(Stage::SplitDebug, || checked_debug(build_id, &roots));
        problems.extend(
            rejected
                .iter()
                .map(|candidate| format!("mismatched split symbols: {candidate}")),
        );
        let mapped = tree.join(original.strip_prefix("/").unwrap_or(original));

        if let Some(parent) = mapped.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        if !mapped.is_symlink() {
            let _ = std::os::unix::fs::symlink(original, &mapped);
        }

        aliases.insert(filename.to_owned());

        if let Some(debug) = debug {
            debug_files.insert(filename.to_owned(), debug);
        }
    }

    if result.returncode != 0 {
        let stderr = result.stderr.trim();
        problems.push(if stderr.is_empty() {
            "perf buildid-list failed".into()
        } else {
            stderr.to_owned()
        });
    }

    (problems, aliases, debug_files)
}

/// A private temporary directory (Python `TemporaryDirectory(prefix=...)`), removed on drop.
struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    fn new(prefix: &str) -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let path =
            std::env::temp_dir().join(format!("{prefix}{}-{nanos:x}-{serial}", std::process::id()));
        std::fs::create_dir(&path)?;

        Ok(Self(path))
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn with(status: &Value, entries: &[(&str, Value)]) -> Value {
    let mut dict = status.as_dict().cloned().unwrap_or_else(Dict::new);

    for (key, value) in entries {
        dict.insert(*key, value.clone());
    }

    Value::Dict(dict)
}

/// Python `decode(directory, source, status)`: the samples of one source and its coverage.
pub fn decode(
    directory: &Path,
    source: &str,
    status: Value,
    progress: &Scope<'_>,
) -> (Vec<Sample>, Value) {
    progress.run(Stage::Decode, || {
        let data = directory.join(data_file(source));
        let executable = which("perf");

        if status["status"].s() == "unavailable" {
            return (Vec::new(), status);
        }

        let Some(executable) = executable.filter(|_| data.is_file()) else {
            let reason = if which("perf").is_none() {
                "perf decoder missing"
            } else {
                "perf data missing"
            };
            return (
                Vec::new(),
                with(
                    &status,
                    &[("status", "unavailable".into()), ("reason", reason.into())],
                ),
            );
        };

        let tree = match TemporaryDirectory::new("stilra-symfs-") {
            Ok(tree) => tree,
            Err(error) => {
                return (
                    Vec::new(),
                    with(
                        &status,
                        &[
                            ("status", "unavailable".into()),
                            ("reason", error.to_string().into()),
                        ],
                    ),
                );
            }
        };

        let (mut problems, aliases, debug_files) =
            symbol_tree(&executable, &data, &tree.0, progress);
        let cache = tree.0.join("cache");
        let argv = [
            executable.as_os_str(),
            OsStr::new("--buildid-dir"),
            cache.as_os_str(),
            OsStr::new("script"),
            OsStr::new("-i"),
            data.as_os_str(),
            OsStr::new("--ns"),
            OsStr::new("--no-inline"),
            OsStr::new("--show-kernel-path"),
            OsStr::new("--show-lost-events"),
            OsStr::new("--symfs"),
            tree.0.as_os_str(),
            OsStr::new("-F"),
            OsStr::new("comm,pid,tid,time,period,event,ip,sym,dso,dsoff"),
        ];
        let result = progress.run(Stage::PerfScript, || command(&argv, None));

        if result.returncode != 0 {
            let reason = Value::from(result.stderr.trim());
            return (
                Vec::new(),
                with(
                    &status,
                    &[("status", "unavailable".into()), ("reason", reason)],
                ),
            );
        }

        // Retain the line index through symbolization, as before the stage wrapper.
        let (_lines, dropped, mut rows) = progress.run(Stage::PerfParse, || {
            selected_samples(&result.stdout, &aliases, source)
        });
        progress.run(Stage::SplitSymbols, || {
            resolve_split(&mut rows, &debug_files, &mut problems, progress);
        });
        let loss = obj! { "dropped" => Value::Null, "overwritten" => 0, "lane_exhausted" => 0 };
        let problems = Value::List(problems.into_iter().map(Value::from).collect());
        let status = with(
            &status,
            &[
                ("symbol_problems", problems),
                ("lost_records", dropped.into()),
                ("loss", loss),
            ],
        );

        (rows, status)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_decode_leaf_first() {
        let aliases: HashSet<String> = ["/bin/wm".to_owned()].into();
        let text = "wm 1/2 3.000000004: 997 software/cpu-clock/u:\n\
                    \t abc main (/bin/wm+0x1c)\n\
                    \t def abc (/lib/other.so)\n\
                    \n";
        let rows = samples(text.split_inclusive('\n'), &aliases);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].timestamp_ns, 3_000_000_004);
        assert_eq!(rows[0].leaf_first[0].function, "main");
        assert_eq!(rows[0].leaf_first[0].offset, Some(0x1c));
        assert_eq!(rows[0].leaf_first[1].function, "[unknown]");
    }
}
