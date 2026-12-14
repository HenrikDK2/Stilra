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
}

pub(super) struct Manifest {
    reference: String,
    pub revision: Option<String>,
    requested: usize,
    args: Vec<String>,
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
        }
    }

    fn json(&self) -> Json {
        let relative = |name| Json::Str(format!("run-{:03}/{name}", self.index));
        let number = |value: Option<i32>| value.map_or(Json::Null, |v| Json::Num(f64::from(v)));
        object([
            ("index", Json::Num(self.index as f64)),
            ("command", strings(&self.command)),
            ("exit_code", number(self.status.and_then(|s| s.code()))),
            ("signal", number(self.status.and_then(|s| s.signal()))),
            (
                "success",
                Json::Bool(self.status.is_some_and(|s| s.success())),
            ),
            ("error", text(&self.error)),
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
        ])
    }
}

impl Manifest {
    pub fn new(options: &Options) -> Self {
        Self {
            reference: options.reference.clone(),
            revision: None,
            requested: options.runs,
            args: options.stress.clone(),
            runs: Vec::new(),
            error: None,
            state: "preparing",
        }
    }

    pub fn write(&self, paths: &Paths) -> io::Result<()> {
        let json = object([
            ("schema_version", Json::Num(1.0)),
            ("requested_ref", Json::Str(self.reference.clone())),
            ("resolved_revision", text(&self.revision)),
            ("profile", Json::Str("release".into())),
            ("runtime_umask", Json::Str("077".into())),
            ("runs_requested", Json::Num(self.requested as f64)),
            (
                "workload",
                object([
                    ("recipe", Json::Str("bench-stress".into())),
                    ("args", strings(&self.args)),
                ]),
            ),
            ("worktree", Json::Str(paths.worktree.display().to_string())),
            ("target_directory", Json::Str(".target".into())),
            (
                "cleanup_policy",
                Json::Str("remove after complete evidence and ZIP; retain if copying, manifest, archive or removal fails".into()),
            ),
            ("state", Json::Str(self.state.into())),
            ("runs", Json::Arr(self.runs.iter().map(Run::json).collect())),
            ("error", text(&self.error)),
        ]);
        atomic_write(&paths.directory, &json.write())
    }
}

fn atomic_write(directory: &Path, text: &str) -> io::Result<()> {
    let staging = directory.join("manifest.json.partial");
    fs::write(&staging, format!("{text}\n"))?;
    fs::rename(staging, directory.join("manifest.json"))
}
