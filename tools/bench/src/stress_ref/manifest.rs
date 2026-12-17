//! Revision, workload, command and status evidence is written before and after each run.

use super::{options::Options, paths::Paths};
use crate::common::json::Json;
use std::fs;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;

pub(super) struct Run {
    pub index: usize,
    pub command: Vec<String>,
    pub status: Option<ExitStatus>,
    pub error: Option<String>,
    pub seconds: f64,
    pub harness: bool,
    pub captures: bool,
    pub workload: Option<(usize, Vec<String>)>,
    /// `oom`, `build`, `no-metrics` or `timeout` when the run left no usable data.
    pub failure_kind: Option<&'static str>,
}

pub(super) struct Manifest {
    reference: String,
    pub revision: Option<String>,
    requested: usize,
    workloads: Vec<Vec<String>>,
    batch: bool,
    profile: String,
    lane: Option<String>,
    repeats: usize,
    pub runs: Vec<Run>,
    pub error: Option<String>,
    pub state: &'static str,
}

fn object(fields: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
    Json::Obj(
        fields
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
    )
}

fn text(value: &Option<String>) -> Json {
    value
        .as_ref()
        .map_or(Json::Null, |value| Json::Str(value.clone()))
}

fn strings(values: &[String]) -> Json {
    Json::Arr(values.iter().cloned().map(Json::Str).collect())
}

fn workload(args: &[String]) -> Json {
    object([
        ("recipe", Json::Str("bench-stress".into())),
        ("args", strings(args)),
    ])
}

impl Run {
    pub fn new(index: usize, command: Vec<String>) -> Self {
        Self {
            index,
            command,
            status: None,
            error: None,
            seconds: 0.0,
            harness: false,
            captures: false,
            workload: None,
            failure_kind: None,
        }
    }

    fn json(&self) -> Json {
        let relative = |name| Json::Str(format!("run-{:03}/{name}", self.index));
        let number = |value: Option<i32>| value.map_or(Json::Null, |v| Json::Num(f64::from(v)));
        let mut fields = vec![
            ("index", Json::Num(self.index as f64)),
            ("command", strings(&self.command)),
            ("exit_code", number(self.status.and_then(|s| s.code()))),
            ("signal", number(self.status.and_then(|s| s.signal()))),
            (
                "success",
                Json::Bool(self.error.is_none() && self.status.is_some_and(|s| s.success())),
            ),
            ("error", text(&self.error)),
            (
                "failure_kind",
                self.failure_kind
                    .map_or(Json::Null, |k| Json::Str(k.into())),
            ),
            ("seconds", Json::Num(self.seconds)),
            ("console_log", relative("console.log")),
            (
                "harness_log",
                if self.harness {
                    relative("bench-stress.log")
                } else {
                    Json::Null
                },
            ),
            (
                "captures",
                if self.captures {
                    relative("captures")
                } else {
                    Json::Null
                },
            ),
        ];
        if let Some((index, args)) = &self.workload {
            fields.extend([
                ("workload_index", Json::Num(*index as f64)),
                ("workload", workload(args)),
            ]);
        }
        object(fields)
    }
}

impl Manifest {
    pub fn new(options: &Options) -> Self {
        Self {
            reference: options.reference.clone(),
            revision: None,
            requested: options.runs * options.workloads.len(),
            workloads: options.workloads.clone(),
            batch: options.batch,
            profile: options.profile.clone(),
            lane: options.lane.clone(),
            repeats: options.runs,
            runs: Vec::new(),
            error: None,
            state: "preparing",
        }
    }

    pub fn write(&self, paths: &Paths) -> io::Result<()> {
        let mut fields = vec![
            ("schema_version", Json::Num(if self.batch { 2.0 } else { 1.0 })),
            ("requested_ref", Json::Str(self.reference.clone())),
            ("resolved_revision", text(&self.revision)),
            ("profile", Json::Str(self.profile.clone())),
            ("lane", text(&self.lane)),
            ("runtime_umask", Json::Str("077".into())),
            ("runs_requested", Json::Num(self.requested as f64)),
            (
                "workload",
                if self.batch { Json::Null } else { workload(&self.workloads[0]) },
            ),
            ("worktree", Json::Str(paths.worktree.display().to_string())),
            ("worktree_cached", Json::Bool(paths.cached)),
            ("target_directory", Json::Str(".target".into())),
            (
                "cleanup_policy",
                Json::Str("uncached: remove after complete evidence and ZIP, retain if copying, manifest, archive or removal fails; cached: keep in the build cache and evict by size".into()),
            ),
            ("state", Json::Str(self.state.into())),
            ("runs", Json::Arr(self.runs.iter().map(Run::json).collect())),
            ("error", text(&self.error)),
        ];
        if self.batch {
            fields.extend([
                ("runs_per_workload", Json::Num(self.repeats as f64)),
                (
                    "workloads",
                    Json::Arr(self.workloads.iter().map(|args| workload(args)).collect()),
                ),
            ]);
        }
        atomic_write(&paths.directory, &object(fields).write())
    }
}

fn atomic_write(directory: &Path, text: &str) -> io::Result<()> {
    let staging = directory.join("manifest.json.partial");
    fs::write(&staging, format!("{text}\n"))?;
    fs::rename(staging, directory.join("manifest.json"))
}
