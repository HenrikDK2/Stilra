//! Whether an app's process tree is still working, from `/proc`: the readiness signal a
//! wait checks before it skips virtual time or samples the screen. Apps read real time
//! plus skips, so a skip while a worker thread still loads a folder, an icon theme or a
//! clipboard transfer moves the app's deadlines (first-frame holds, slow-load notices,
//! transfer timeouts) past work a fast machine would have finished: the app then shows an
//! unfinished state as settled. Waits skip and sample only once every thread sleeps.

use std::fs;

/// Thread name of stilra-sys's virtual clock helper (`vclock.rs`).
const HELPER: &str = "vclock";

/// One sample of a process tree.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Activity {
    /// CPU time of every live thread so far, in nanoseconds (`schedstat`).
    pub cpu_ns: u64,
    /// Threads running, waiting for a CPU or in uninterruptible IO (`R` or `D`), as
    /// `name[tid] state`.
    pub running: Vec<String>,
    /// Every live thread as `name[tid]` with its CPU time so far.
    threads: Vec<(String, u64)>,
}

impl Activity {
    /// Samples `pid` and every process it started, thread by thread.
    pub fn of(pid: u32) -> Self {
        let mut sample = Self::default();
        let mut pending = vec![pid];

        while let Some(pid) = pending.pop() {
            let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
                continue;
            };

            for task in tasks.flatten() {
                let path = task.path();
                let cpu: u64 = fs::read_to_string(path.join("schedstat"))
                    .ok()
                    .and_then(|line| line.split_whitespace().next()?.parse().ok())
                    .unwrap_or(0);
                let stat = fs::read_to_string(path.join("stat")).unwrap_or_default();
                let (head, rest) = stat.rsplit_once(')').unwrap_or_default();
                let (tid, name) = head.split_once(" (").unwrap_or_default();
                let label = format!("{name}[{tid}]");
                let state = rest.split_whitespace().next().unwrap_or("");

                // The virtual clock helper re-arms timers on every harness step, zero
                // steps included; the work a due timer starts runs on other threads.
                if name == HELPER {
                    continue;
                }

                if state == "R" || state == "D" {
                    sample.running.push(format!("{label} {state}"));
                }

                sample.cpu_ns += cpu;
                sample.threads.push((label, cpu));
                pending.extend(
                    fs::read_to_string(path.join("children"))
                        .unwrap_or_default()
                        .split_whitespace()
                        .filter_map(|child| child.parse::<u32>().ok()),
                );
            }
        }

        sample
    }

    /// Whether the tree worked between `self` and the later sample `now`, or still works.
    pub fn busy_since(&self, now: &Self) -> bool {
        !now.running.is_empty() || now.cpu_ns != self.cpu_ns
    }

    /// The threads that kept the tree busy between `self` and `now`, for a failure message.
    pub fn busy_threads(&self, now: &Self) -> Vec<String> {
        let mut busy = now.running.clone();
        let before: std::collections::HashMap<&str, u64> = self
            .threads
            .iter()
            .map(|(label, cpu)| (label.as_str(), *cpu))
            .collect();

        let named: std::collections::HashSet<&str> = now
            .running
            .iter()
            .filter_map(|entry| entry.split(' ').next())
            .collect();

        for (label, cpu) in &now.threads {
            let named = named.contains(label.as_str());

            if !named && before.get(label.as_str()) != Some(cpu) {
                busy.push(format!("{label} used CPU"));
            }
        }

        busy
    }

    /// Both samples as one tree.
    pub fn join(mut self, other: Self) -> Self {
        self.cpu_ns += other.cpu_ns;
        self.running.extend(other.running);
        self.threads.extend(other.threads);

        self
    }
}
