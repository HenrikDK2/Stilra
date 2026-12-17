//! Keep the compositor log of a run in `run-NNN/wm-log.txt`: the last lines of each level, so a
//! failed or odd run can be explained after the worktree is gone.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// Lines kept per level.
const KEEP: usize = 40;
const LEVELS: [&str; 5] = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"];

fn level(line: &str) -> Option<&'static str> {
    LEVELS.into_iter().find(|level| {
        line.split(|c: char| !c.is_ascii_alphabetic())
            .filter(|word| !word.is_empty())
            .take(4)
            .any(|word| word == *level)
    })
}

/// Group `log` lines by level (a line without one follows the previous line's level) and keep
/// the last `KEEP` of each. `None` when no line has a level.
pub(super) fn tails(log: &str) -> Option<String> {
    let mut groups: Vec<Vec<&str>> = vec![Vec::new(); LEVELS.len()];
    let mut current = None;
    for line in log.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(found) = level(line) {
            current = LEVELS.iter().position(|l| *l == found);
        }
        if let Some(index) = current {
            groups[index].push(line);
        }
    }
    let mut out = String::new();
    for (name, lines) in LEVELS.iter().zip(&groups).filter(|(_, g)| !g.is_empty()) {
        let _ = writeln!(
            out,
            "## {name}: last {} of {} lines",
            lines.len().min(KEEP),
            lines.len()
        );
        for line in &lines[lines.len().saturating_sub(KEEP)..] {
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }
    (!out.is_empty()).then_some(out)
}

/// Write `wm-log.txt` into `run` from its harness and console logs; best effort.
pub(super) fn keep(run: &Path) {
    let log: String = ["bench-stress.log", "console.log"]
        .iter()
        .filter_map(|name| fs::read_to_string(run.join(name)).ok())
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(text) = tails(&log) {
        let _ = fs::write(run.join("wm-log.txt"), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_lines_of_each_level() {
        let mut log = String::new();
        for i in 0..50 {
            let _ = writeln!(log, "2026-01-01 INFO wm: tick {i}");
        }
        log.push_str("2026-01-01 ERROR wm: boom\n  caused by: x\nplain text\n");
        let text = tails(&log).unwrap();
        assert!(text.contains("## ERROR: last 3 of 3 lines"), "{text}");
        assert!(text.contains("## INFO: last 40 of 50 lines"));
        assert!(text.contains("tick 49") && !text.contains("tick 9\n"));
        assert!(tails("no levels here\n").is_none());
    }
}
