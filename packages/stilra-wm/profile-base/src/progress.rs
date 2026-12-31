//! A bounded, best-effort snapshot of the current stack-analysis stage, not report coverage.
//! Concurrent reruns and failed writes can leave an older attempt's last transition visible.
//! Times belong to this analysis attempt; offline rebuilds can run on another boot or host.
//! Joining capture times requires separately established matching clock and boot identity.

use crate::json::Value;
use crate::obj;
use std::cell::Cell;
use std::io::Write;
use std::path::Path;

#[cfg(test)]
mod tests;

/// Fixed labels keep commands, paths and symbol names out of the diagnostic.
#[derive(Clone, Copy)]
pub enum Stage {
    Stacks,
    PerfRecords,
    Decode,
    PerfSelect,
    BuildIds,
    MappedElf,
    SplitDebug,
    PerfScript,
    PerfParse,
    SplitSymbols,
    ElfSegments,
    Addr2line,
    InlineParse,
    InlineApply,
    Graphs,
    Heap,
    Spans,
    Serialize,
    Publish,
    Markdown,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Stacks => "stacks",
            Self::PerfRecords => "perf_records",
            Self::Decode => "perf_decode",
            Self::PerfSelect => "perf_select",
            Self::BuildIds => "buildid_list",
            Self::MappedElf => "mapped_elf",
            Self::SplitDebug => "split_debug",
            Self::PerfScript => "perf_script",
            Self::PerfParse => "perf_parse",
            Self::SplitSymbols => "split_symbols",
            Self::ElfSegments => "elf_segments",
            Self::Addr2line => "addr2line",
            Self::InlineParse => "inline_parse",
            Self::InlineApply => "inline_apply",
            Self::Graphs => "stack_graphs",
            Self::Heap => "retained_heap",
            Self::Spans => "exclusive_spans",
            Self::Serialize => "stacks_serialize",
            Self::Publish => "stacks_publish",
            Self::Markdown => "stacks_markdown",
        }
    }
}

/// Each analyzer invocation has its own monotonic reference, including concurrent reruns.
pub struct Progress<'a> {
    directory: &'a Path,
    capture_id: Option<&'a str>,
    started_ns: u64,
    failed: Cell<bool>,
}

impl<'a> Progress<'a> {
    pub fn new(directory: &'a Path, capture_id: &'a Value) -> Self {
        let identity = capture_id.s();
        // Live captures use uuid4().hex. Do not copy arbitrary legacy directory names.
        let capture_id = (identity.len() == 32 && identity.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(identity);
        Self {
            directory,
            capture_id,
            started_ns: stilra_sys::time::monotonic_ns(),
            failed: Cell::new(false),
        }
    }

    pub fn scope(&self) -> Scope<'_> {
        Scope {
            progress: self,
            source: "none",
            item: None,
        }
    }
}

/// Borrowed source/item context; nested stages share only their diagnostic failure latch.
#[derive(Clone, Copy)]
pub struct Scope<'a> {
    progress: &'a Progress<'a>,
    source: &'static str,
    item: Option<usize>,
}

impl Scope<'_> {
    pub fn source(self, source: &str) -> Self {
        Self {
            source: match source {
                "cpu" => "cpu",
                "off_cpu" => "off_cpu",
                _ => "none",
            },
            item: None,
            ..self
        }
    }

    pub fn item(self, item: usize) -> Self {
        Self {
            item: Some(item),
            ..self
        }
    }

    /// `returned` means the operation returned, including errors and unavailable evidence.
    /// It does not mean the operation succeeded or that the remaining report is complete.
    pub fn run<T>(self, stage: Stage, operation: impl FnOnce() -> T) -> T {
        let entered_ns = stilra_sys::time::monotonic_ns();
        self.write(stage, entered_ns, "running");
        let result = operation();
        self.write(stage, entered_ns, "returned");
        result
    }

    fn write(self, stage: Stage, entered_ns: u64, transition: &'static str) {
        if self.progress.failed.get() {
            return;
        }

        let snapshot = obj! {
            "schema_version" => 1,
            "capture_id" => self.progress.capture_id,
            "analyzer" => "stacks",
            "analyzer_start_ns" => self.progress.started_ns,
            "stage" => stage.name(),
            "source" => self.source,
            "item_index" => self.item,
            "stage_entered_ns" => entered_ns,
            "observed_ns" => stilra_sys::time::monotonic_ns(),
            "state" => transition,
        };

        if crate::files::atomic(
            self.progress.directory,
            "report-stage.json",
            &crate::files::pretty(&snapshot),
        )
        .is_err()
        {
            self.progress.failed.set(true);
            if let Err(error) = writeln!(
                std::io::stderr().lock(),
                "stilra-profile: report stage diagnostic unavailable"
            ) {
                stilra_log::warn!("profile", "cannot report the lost diagnostic: {error}");
            }
        }
    }
}
