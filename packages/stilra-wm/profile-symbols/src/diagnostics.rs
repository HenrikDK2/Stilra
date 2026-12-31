//! Opt-in finalization observations; scope exit is not a success verdict.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const MAX_EVENTS: usize = 2048;
static ENABLED: OnceLock<bool> = OnceLock::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
static EVENTS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
pub enum Stage {
    Finalization,
    PerfInterrupt,
    CompositorDump,
    PerfClose,
    ComponentDumps,
    Report,
    ReportBuild,
    ReportSections,
    ReportAnalyzers,
    ReportPublish,
    StackPrepare,
    StackAnalysis,
    StackDecode,
    StackGraphs,
    StackCpuSpans,
    StackPublish,
    PerfDecode,
    SymbolTree,
    BuildIdList,
    MappedElfValidation,
    PerfScript,
    PerfParse,
    SplitSymbols,
    CommandPerf,
    CommandReadelf,
    CommandAddr2line,
    CommandOther,
    CommandReap,
    StdinJoin,
    StdoutJoin,
    StderrJoin,
}

impl Stage {
    fn label(self) -> &'static str {
        match self {
            Self::Finalization => "finalization",
            Self::PerfInterrupt => "perf-interrupt",
            Self::CompositorDump => "compositor-dump",
            Self::PerfClose => "perf-close",
            Self::ComponentDumps => "component-dumps",
            Self::Report => "report",
            Self::ReportBuild => "report-build",
            Self::ReportSections => "report-sections",
            Self::ReportAnalyzers => "report-analyzers",
            Self::ReportPublish => "report-publish",
            Self::StackPrepare => "stack-prepare",
            Self::StackAnalysis => "stack-analysis",
            Self::StackDecode => "stack-decode",
            Self::StackGraphs => "stack-graphs",
            Self::StackCpuSpans => "stack-cpu-spans",
            Self::StackPublish => "stack-publish",
            Self::PerfDecode => "perf-decode",
            Self::SymbolTree => "symbol-tree",
            Self::BuildIdList => "buildid-list",
            Self::MappedElfValidation => "mapped-elf-validation",
            Self::PerfScript => "perf-script",
            Self::PerfParse => "perf-parse",
            Self::SplitSymbols => "split-symbols",
            Self::CommandPerf => "command-perf",
            Self::CommandReadelf => "command-readelf",
            Self::CommandAddr2line => "command-addr2line",
            Self::CommandOther => "command-other",
            Self::CommandReap => "command-reap",
            Self::StdinJoin => "command-stdin-join",
            Self::StdoutJoin => "command-stdout-join",
            Self::StderrJoin => "command-stderr-join",
        }
    }
}

/// Classify only known tool names; never retain the executable path or arguments.
pub fn command_stage(program: &OsStr) -> Stage {
    match Path::new(program).file_name().and_then(OsStr::to_str) {
        Some("perf") => Stage::CommandPerf,
        Some("readelf") => Stage::CommandReadelf,
        Some("addr2line") => Stage::CommandAddr2line,
        _ => Stage::CommandOther,
    }
}

pub struct Scope(Option<(Stage, u64)>);

pub fn stage(stage: Stage) -> Scope {
    let enabled =
        *ENABLED.get_or_init(|| std::env::var("STILRA_PROFILE_DIAGNOSTICS").as_deref() == Ok("1"));
    let scope = Scope(enabled.then(|| (stage, NEXT.fetch_add(1, Ordering::Relaxed))));
    scope.emit("begin", 0, 0);
    scope
}

pub fn during<T>(label: Stage, action: impl FnOnce() -> T) -> T {
    let _scope = stage(label);
    action()
}

impl Scope {
    pub fn child_started(&self, pid: u32) {
        self.emit("child-spawn", pid, 0);
    }

    pub fn child_finished(&self, pid: u32, status: Option<i32>) {
        self.emit(
            if status.is_some() {
                "child-exit"
            } else {
                "child-unfinished"
            },
            pid,
            status.unwrap_or(0),
        );
    }

    fn emit(&self, event: &'static str, child_pid: u32, exit_code: i32) {
        let Some((stage, span)) = self.0 else {
            return;
        };

        let index = EVENTS.fetch_add(1, Ordering::Relaxed);
        if index > MAX_EVENTS {
            return;
        }

        let (label, event) = if index == MAX_EVENTS {
            ("diagnostics", "limit")
        } else {
            (stage.label(), event)
        };
        let monotonic_ns = stilra_sys::time::monotonic_ns();
        let process_cpu_ns = stilra_sys::scheduling::process_cpu_ns();
        let pid = std::process::id();
        let row = format!(
            "profile-diagnostic {{\"schema_version\":1,\"stage\":\"{label}\",\"event\":\"{event}\",\"span\":{span},\"monotonic_ns\":{monotonic_ns},\"pid\":{pid},\"process_cpu_ns\":{process_cpu_ns},\"child_pid\":{child_pid},\"exit_code\":{exit_code}}}\n"
        );
        let mut stderr = io::stderr().lock();
        if let Err(error) = stderr
            .write_all(row.as_bytes())
            .and_then(|()| stderr.flush())
        {
            stilra_log::warn!("profile", "cannot write a stage diagnostic: {error}");
        }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.emit("end", 0, 0);
    }
}

#[cfg(test)]
mod tests;
