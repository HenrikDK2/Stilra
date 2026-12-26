//! Private desktop log scanning: a warning or error not excused by the current step's rules fails.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use stilra_tool_common::Result;
use stilra_tool_common::rx::{Regex, re};

const DAEMON_PROBLEM: &str = r"^\[[WE]\]\[|^[WE] \d\d:|-(?:WARNING|CRITICAL|ERROR) \*\*:";
const RECORD: &str = r"\blevel=(Warn|Error) component=\S+ category=(\S+).*? msg=(.*)";
const PANIC: &str =
    r"(?i)panicked at|segmentation fault|fatal signal|core dumped|assertion .* failed";

pub struct Rule {
    pub category: String,
    pub pattern: Regex,
    pub level: String,
}

/// Anchor `pattern` so that it must match a whole message (Python `fullmatch`).
pub fn full(pattern: &str) -> Result<Regex> {
    Regex::new(&format!("^(?:{pattern})$"))
        .map_err(|error| format!("bad pattern {pattern:?}: {error}"))
}

pub struct Guard {
    roots: Vec<PathBuf>,
    daemon_warnings: HashMap<String, Regex>,
    step: String,
    started: Instant,
    rules: Vec<Rule>,
    positions: HashMap<PathBuf, (u64, u64)>,
}

impl Guard {
    pub fn new(roots: Vec<PathBuf>, daemon_warnings: HashMap<String, Regex>) -> Result<Guard> {
        for root in &roots {
            fs::create_dir_all(root.join("apps"))
                .map_err(|error| format!("{}: {error}", root.display()))?;
        }

        Ok(Guard {
            roots,
            daemon_warnings,
            step: "start greeter".to_string(),
            started: Instant::now(),
            rules: Vec::new(),
            positions: HashMap::new(),
        })
    }

    pub fn step(&self) -> &str {
        &self.step
    }

    /// Start `name`; the previous step's remaining log lines are checked against its own rules.
    pub fn begin(&mut self, name: &str, rules: Vec<Rule>) -> Result<()> {
        self.scan()?;
        self.record_time();
        self.step = name.to_string();
        self.rules = rules;

        Ok(())
    }

    /// The suite prints these lines with JOURNEY_TIMING=1 to locate slow steps.
    pub fn record_time(&mut self) {
        let now = Instant::now();
        eprintln!(
            "journey-step {:.3} {}",
            now.duration_since(self.started).as_secs_f64(),
            self.step
        );
        self.started = now;
    }

    pub fn scan(&mut self) -> Result<()> {
        self.scan_logs(false)
    }

    pub fn finish(&mut self) -> Result<()> {
        self.scan_logs(true)
    }

    fn scan_logs(&mut self, final_scan: bool) -> Result<()> {
        for root in self.roots.clone() {
            for path in logs_in(&root)?
                .into_iter()
                .chain(logs_in(&root.join("apps"))?)
            {
                self.scan_file(&root, &path, final_scan)?;
            }
        }

        Ok(())
    }

    fn excused(&self, level: &str, category: &str, message: &str) -> bool {
        self.rules.iter().any(|rule| {
            rule.level == level && rule.category == category && rule.pattern.is_match(message)
        })
    }

    fn scan_file(&mut self, root: &Path, path: &Path, final_scan: bool) -> Result<()> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let daemon = if path.parent() == Some(root) {
            self.daemon_warnings.get(&name).cloned()
        } else {
            None
        };
        let in_apps = path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "apps");
        let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let meta = file
            .metadata()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let (inode, mut offset) = self.positions.get(path).copied().unwrap_or((0, 0));
        let mut reader = BufReader::new(file);

        if inode == meta.ino() && offset <= meta.len() {
            reader
                .seek(SeekFrom::Start(offset))
                .map_err(|error| error.to_string())?;
        } else {
            offset = 0;
        }

        let mut raw = Vec::new();

        loop {
            raw.clear();

            if reader
                .read_until(b'\n', &mut raw)
                .map_err(|error| error.to_string())?
                == 0
                || (!final_scan && raw.last() != Some(&b'\n'))
            {
                return Ok(());
            }

            offset += raw.len() as u64;
            self.positions
                .insert(path.to_path_buf(), (meta.ino(), offset));
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end();

            if !self.problem(line, daemon.as_ref(), in_apps) {
                continue;
            }

            return Err(format!("{} [{name}] {line}", self.step));
        }
    }

    /// Whether `line` is a failure in this step.
    fn problem(&self, line: &str, daemon: Option<&Regex>, in_apps: bool) -> bool {
        if let Some(record) = re(RECORD).captures(line) {
            return !self.excused(&record[1], &record[2], &record[3]);
        }

        match daemon {
            Some(allowed) if re(DAEMON_PROBLEM).is_match(line) => !allowed.is_match(line),
            _ => in_apps && re(PANIC).is_match(line),
        }
    }
}

fn logs_in(directory: &Path) -> Result<Vec<PathBuf>> {
    let report = |error| format!("{}: {error}", directory.display());
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).map_err(report)? {
        let path = entry.map_err(report)?.path();
        if path.extension().is_some_and(|ext| ext == "log") {
            crate::ensure!(path.is_file(), "not a readable file: {}", path.display());
            found.push(path);
        }
    }

    found.sort_unstable();
    Ok(found)
}
