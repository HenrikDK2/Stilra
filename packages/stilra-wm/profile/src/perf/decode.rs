//! Offline `perf script` callchain decoding against a private symbol tree.

mod build_ids;
mod symbol_tree;

use super::run::Completed;
use super::{CPU_EVENT, command, data_file, parse, which};
use symbol_tree::{TemporaryDirectory, symbol_tree};

use crate::diagnostics::{self, Stage as DiagnosticStage};
use crate::json::{Dict, Value};
use crate::obj;
use crate::perf_symbols::resolve_split;
use crate::report::progress::{Scope, Stage};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;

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

/// Parse `perf script` output; only modules in `aliases` keep their function names.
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

/// The samples `perf script` finished printing before its output was cut.
fn whole_samples(text: &str) -> &str {
    text.rfind("\n\n").map_or("", |end| &text[..end + 1])
}

/// Say from when on the stacks are missing: `perf script` prints them in time order.
fn cut_reason(problem: &str, rows: &[Sample]) -> String {
    match rows.iter().map(|row| row.timestamp_ns).max() {
        Some(last) => format!("{problem}: stacks after monotonic {last} ns are missing"),
        None => format!("{problem}: its stacks are missing"),
    }
}

fn with(status: &Value, entries: &[(&str, Value)]) -> Value {
    let mut dict = status.as_dict().cloned().unwrap_or_else(Dict::new);

    for (key, value) in entries {
        dict.insert(*key, value.clone());
    }

    Value::Dict(dict)
}

/// Every sample of `data` as text, its symbols looked up in `tree`.
fn script(executable: &Path, data: &Path, tree: &Path) -> Completed {
    let cache = tree.join("cache");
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
        tree.as_os_str(),
        OsStr::new("-F"),
        OsStr::new("comm,pid,tid,time,period,event,ip,sym,dso,dsoff"),
    ];

    command(&argv, None)
}

/// The samples of one source and its coverage.
pub fn decode(
    directory: &Path,
    source: &str,
    status: Value,
    progress: &Scope<'_>,
) -> (Vec<Sample>, Value) {
    progress.run(Stage::Decode, || {
        let _decode = diagnostics::stage(DiagnosticStage::PerfDecode);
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
        let result = progress.run(Stage::PerfScript, || {
            diagnostics::during(DiagnosticStage::PerfScript, || {
                script(&executable, &data, &tree.0)
            })
        });

        if result.returncode != 0 && !result.cut {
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
            let _parse = diagnostics::stage(DiagnosticStage::PerfParse);
            let text = if result.cut {
                whole_samples(&result.stdout)
            } else {
                &result.stdout
            };
            selected_samples(text, &aliases, source)
        });
        let status = if result.cut {
            with(
                &status,
                &[
                    ("status", "partial".into()),
                    ("reason", cut_reason(&result.stderr, &rows).into()),
                ],
            )
        } else {
            status
        };
        progress.run(Stage::SplitSymbols, || {
            let _symbols = diagnostics::stage(DiagnosticStage::SplitSymbols);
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
mod tests;
