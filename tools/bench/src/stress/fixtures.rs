//! `--fixtures DIR`: record the synthetic workload as small replayable inputs for crate benches.
//! The format and loader live in `stilra-fixtures`; streams: `input`, `commits`, `wakeups`,
//! `files-tree`, `panel`. Nothing here reads a real profile capture.

use super::services;
use crate::common::Result;
use crate::stress_load::{Kind, commit_shape};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use stilra_fixtures::{Record, write};

pub(super) struct Recorder {
    dir: PathBuf,
    start: Instant,
    input: Vec<Record>,
    commits: Vec<Record>,
    wakeups: Vec<Record>,
}

impl Recorder {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            start: Instant::now(),
            input: Vec::new(),
            commits: Vec::new(),
            wakeups: Vec::new(),
        }
    }

    fn ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn record(&self, kind: &str, fields: Vec<String>) -> Record {
        Record {
            at_ms: self.ms(),
            kind: kind.into(),
            fields,
        }
    }

    pub(super) fn key(&mut self, combo: &str) {
        let record = self.record("key", vec![combo.into()]);
        self.input.push(record);
    }

    /// A pointer command such as `move 10 20`, `drag left 5 6` or `button left up`.
    pub(super) fn pointer(&mut self, command: &str) {
        let fields = command.split_whitespace().map(str::to_owned).collect();
        let record = self.record("pointer", fields);
        self.input.push(record);
    }

    /// A pause the harness waits out (`source` names it), at the time it starts.
    pub(super) fn sleep(&mut self, source: &str, ms: u64) {
        let record = self.record("sleep", vec![source.into(), ms.to_string()]);
        self.wakeups.push(record);
    }

    /// Client `index` of the plan mapped and committed its first buffer.
    pub(super) fn commit(&mut self, index: usize, kind: Kind) {
        let mut fields = vec![index.to_string()];
        fields.extend(commit_shape(kind));
        let record = self.record("commit", fields);
        self.commits.push(record);
    }

    /// Write every stream; `panel` says the panel update driver ran.
    pub(super) fn finish(mut self, files: &Path, panel: bool) -> Result<()> {
        let ran = self.ms();
        if panel {
            let tick = services::panel_tick_ms().to_string();
            self.wakeups
                .insert(0, Record::new(0, "timer", &["panel-driver", &tick]));
        }
        let updates = if panel {
            services::panel_records(ran)
        } else {
            Vec::new()
        };
        let tree = tree(files).map_err(|e| format!("fixtures files-tree: {e}"))?;
        for (name, records) in [
            ("input", &self.input),
            ("commits", &self.commits),
            ("wakeups", &self.wakeups),
            ("files-tree", &tree),
            ("panel", &updates),
        ] {
            write(&self.dir, name, records).map_err(|e| format!("fixtures {name}: {e}"))?;
        }
        println!("fixtures: wrote 5 streams to {}", self.dir.display());
        Ok(())
    }
}

/// `dir` and `file` records for everything below `root`, sorted, paths relative to it.
fn tree(root: &Path) -> std::io::Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut bytes = String::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let mut entries =
            fs::read_dir(root.join(&relative))?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        let mut folders = Vec::new();
        for entry in entries {
            let path = relative.join(entry.file_name());
            let shown = path.to_string_lossy();
            if entry.file_type()?.is_dir() {
                records.push(Record::new(0, "dir", &[&shown]));
                folders.push(path);
            } else {
                bytes.clear();
                let _ = write!(bytes, "{}", entry.metadata()?.len());
                records.push(Record::new(0, "file", &[&shown, &bytes]));
            }
        }
        // Depth-first in name order.
        pending.extend(folders.into_iter().rev());
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stress-fix-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tree_lists_folders_before_their_files_in_name_order() {
        let root = scratch("tree");
        fs::create_dir_all(root.join("b/inner")).unwrap();
        fs::create_dir(root.join("a")).unwrap();
        fs::write(root.join("a/x.txt"), "12345").unwrap();
        fs::write(root.join("top.txt"), "").unwrap();
        let rows: Vec<_> = tree(&root)
            .unwrap()
            .into_iter()
            .map(|r| format!("{} {}", r.kind, r.fields.join(" ")))
            .collect();
        assert_eq!(
            rows,
            [
                "dir a",
                "dir b",
                "file top.txt 0",
                "file a/x.txt 5",
                "dir b/inner"
            ]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recorder_writes_every_stream_and_the_loader_reads_them() {
        let (out, files) = (scratch("out"), scratch("files"));
        fs::write(files.join("n.txt"), "hi").unwrap();
        let mut recorder = Recorder::new(&out);
        recorder.key("Super+Right");
        recorder.pointer("move 3 4");
        recorder.sleep("tap", 100);
        recorder.commit(7, Kind::Filler(1));
        recorder.finish(&files, false).unwrap();

        let load = |name| stilra_fixtures::load_from(&out, name).unwrap();
        assert_eq!(load("input")[0].fields, ["Super+Right"]);
        assert_eq!(load("input")[1].fields, ["move", "3", "4"]);
        assert_eq!(load("wakeups")[0].fields, ["tap", "100"]);
        assert_eq!(
            load("commits")[0].fields,
            ["7", "filler", "1200x900", "2", "terminal", "1"]
        );
        assert_eq!(load("files-tree")[0].fields, ["n.txt", "2"]);
        assert!(load("panel").is_empty());
        let _ = fs::remove_dir_all(out);
        let _ = fs::remove_dir_all(files);
    }

    #[test]
    fn every_written_stream_loads_with_the_panel_driver_too() {
        let (out, files) = (scratch("all-out"), scratch("all-files"));
        let mut recorder = Recorder::new(&out);
        recorder.sleep("idle", 3_000);
        recorder.finish(&files, true).unwrap();
        for name in ["input", "commits", "wakeups", "files-tree", "panel"] {
            assert!(out.join(format!("{name}.fix")).is_file(), "{name}");
            stilra_fixtures::load_from(&out, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        assert_eq!(
            stilra_fixtures::load_from(&out, "wakeups").unwrap()[0].kind,
            "timer"
        );
        let _ = fs::remove_dir_all(out);
        let _ = fs::remove_dir_all(files);
    }

    #[test]
    fn panel_stream_repeats_the_driver_schedule() {
        let rows = services::panel_records(3_000);
        // Tick 4 (scan) is the first call of the 500 ms driver; six ticks fit in 3 s.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].at_ms, 2_000);
        assert_eq!(rows[0].kind, "update");
    }
}
