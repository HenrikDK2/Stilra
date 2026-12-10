//! Shared helpers of the bench executables: scenario deadlines and key injection.

use crate::client::Pipes;
use crate::common::Result;
use crate::session::Session;
use std::fs;
use std::io::Read;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Ends the whole benchmark when a scenario outlives its budget (bench_deadline.py).
///
/// The watchdog kills the process groups of this process's children first, so no compositor
/// outlives the run, then exits with status 1.
pub struct Deadline {
    done: Arc<AtomicBool>,
}

impl Deadline {
    pub fn arm(seconds: u64, label: &'static str) -> Deadline {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let end = Instant::now() + Duration::from_secs(seconds);

        std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                if Instant::now() > end {
                    eprintln!("error: {label} stalled");
                    kill_children();
                    std::process::exit(1);
                }

                std::thread::sleep(Duration::from_millis(50));
            }
        });

        Deadline { done }
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

/// Parent process id from the text of /proc/PID/stat.
fn parent_of(stat: &str) -> Option<u32> {
    let after = stat.rsplit_once(')')?.1;

    after.split_whitespace().nth(1)?.parse().ok()
}

fn kill_children() {
    let me = std::process::id();

    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_string_lossy().parse::<u32>().ok() else {
            continue;
        };

        let stat = fs::read_to_string(entry.path().join("stat")).unwrap_or_default();

        if parent_of(&stat) == Some(me) {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .status();
        }
    }
}

/// Inject key combos through `wm-bench key` and wait for it to finish.
pub fn send_keys(session: &mut Session, keys: &[&str]) -> Result<()> {
    let mut args = vec!["key"];
    args.extend(keys);
    let mut proc = session.bench_tool(
        &args,
        Pipes {
            stdin: false,
            stdout: true,
            stderr: false,
        },
    )?;
    let mut rest = Vec::new();

    // The tool prints nothing; EOF on its pipe means it exited.
    if let Some(stdout) = proc.stdout.as_mut() {
        stdout.read_to_end(&mut rest).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Median of samples (statistics.median).
pub fn median(values: &[f64]) -> f64 {
    crate::stats::median(values)
}

#[cfg(test)]
mod tests {
    use super::parent_of;

    #[test]
    fn parent_follows_the_command_name_with_spaces() {
        assert_eq!(parent_of("12 (a b) c) S 77 1 1"), Some(77));
        assert_eq!(parent_of("garbage"), None);
    }
}
