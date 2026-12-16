//! User-space instructions per process over the whole workload (`perf stat -p`), the noise-free
//! CPU metric. Needs perf with counter access, which cloud containers lack: then the run says so
//! and records nothing.

use crate::common::Result;
use crate::compile::measure::{parse_perf, perf_available};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Result file name inside a capture directory: one `process<TAB>instructions` line each.
pub const FILE: &str = "instructions.tsv";

pub struct Counters {
    runs: Vec<(String, Child, PathBuf)>,
}

/// Attach one `perf stat` to every `(name, pid)` of wm and panel; `None` without perf.
pub fn start(out: &Path, wm: u32, peers: &[(&str, u32)]) -> Option<Counters> {
    if !perf_available() {
        println!("instructions: perf unavailable here; run records CPU seconds only");
        return None;
    }
    let mut runs = Vec::new();
    let watched =
        std::iter::once(("wm", wm)).chain(peers.iter().copied().filter(|(n, _)| *n == "panel"));
    for (name, pid) in watched {
        let file = out.join(format!("perf-{name}.txt"));
        let child = Command::new("perf")
            .args(["stat", "-x,", "-e", "instructions:u", "-p"])
            .arg(pid.to_string())
            .arg("-o")
            .arg(&file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        runs.push((name.to_owned(), child, file));
    }
    Some(Counters { runs })
}

impl Counters {
    /// Interrupt every `perf stat` (it prints totals on SIGINT) and write [`FILE`].
    pub fn stop(self, out: &Path) -> Result<()> {
        let mut lines = String::new();
        for (name, mut child, file) in self.runs {
            let _ = Command::new("kill")
                .args(["-INT", &child.id().to_string()])
                .status();
            let _ = child.wait();
            let text = fs::read_to_string(&file).unwrap_or_default();
            let _ = fs::remove_file(&file);
            if let Some(count) = parse_perf(&text) {
                let _ = writeln!(lines, "{name}\t{count}");
            }
        }
        fs::write(out.join(FILE), lines).map_err(|e| format!("{FILE}: {e}"))
    }
}

/// `(process, instructions)` pairs of a [`FILE`] text.
pub fn parse(text: &str) -> Vec<(String, f64)> {
    text.lines()
        .filter_map(|line| {
            let (name, count) = line.split_once('\t')?;
            Some((name.to_owned(), count.trim().parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn instruction_files_parse_per_process() {
        let rows = super::parse("wm\t1500000000\npanel\t250000\nbroken\nx\tnan?\n");
        assert_eq!(
            rows,
            vec![("wm".into(), 1.5e9), ("panel".into(), 250_000.0)]
        );
        assert!(super::parse("").is_empty());
    }
}
