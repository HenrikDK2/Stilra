//! Batch report parts about the runs themselves: why some left no data, and the mix they ran.

use super::cause;
use std::fs;
use std::path::Path;

/// Report lines naming each failed run's cause, or the effective mix when all finished.
pub fn section(dir: &Path, failed: &[usize], finished: usize) -> Vec<String> {
    let mut md = Vec::new();
    if finished == 0 {
        md.push(format!("**0 of {} runs finished.**", failed.len()));
    }
    if let Some(mix) = effective_mix(dir) {
        md.push(format!("Effective mix: {mix}"));
    }
    if !failed.is_empty() {
        md.push("## Failed runs".into());
        for n in failed {
            md.push(format!(
                "- run-{n:03}: {}",
                cause::of_run(&dir.join(format!("run-{n:03}")))
            ));
        }
    }
    if !md.is_empty() {
        md.push(String::new());
    }
    md
}

/// The mix line (and the auto-sizing note, if any) the first run that printed one reported.
fn effective_mix(dir: &Path) -> Option<String> {
    let mut runs: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    runs.sort();
    runs.iter().find_map(|run| {
        ["bench-stress.log", "console.log"]
            .iter()
            .find_map(|f| mix_from(&fs::read_to_string(run.join(f)).ok()?))
    })
}

fn mix_from(log: &str) -> Option<String> {
    let line = |prefix: &str| {
        log.lines()
            .find_map(|l| l.strip_prefix(prefix))
            .map(|l| l.trim().to_owned())
    };
    let mix = line("bench-stress: ").filter(|_| log.contains(" windows ("))?;
    let sized = line("bench-stress: auto-sized to ");
    Some(match sized {
        Some(note) => format!("auto-sized to {note}"),
        None => mix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_auto_sizing_note_over_the_mix_line() {
        let log = "bench-stress: auto-sized to 40 windows (0 firefox): only 5000 MiB\nbench-stress: 40 windows (0 firefox) on 3 workspaces";
        assert!(
            mix_from(log)
                .unwrap()
                .starts_with("auto-sized to 40 windows")
        );
        let plain = "x\nbench-stress: 100 windows (3 firefox) on 5 workspaces\n";
        assert_eq!(
            mix_from(plain).unwrap(),
            "100 windows (3 firefox) on 5 workspaces"
        );
        assert_eq!(mix_from("nothing"), None);
    }
}
