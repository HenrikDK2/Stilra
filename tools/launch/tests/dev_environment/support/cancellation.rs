//! Observe the developer wrapper's asynchronous reaper within the original test timeout.

use super::{EnvironmentCase, Spawned};
use std::io::ErrorKind;
use std::process::Output;
use std::time::{Duration, Instant};

const ESRCH: i32 = 3;

impl EnvironmentCase {
    pub fn finish_cancelled(&self, child: Spawned, timeout: u64) -> Output {
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let output = self.finish(child, timeout);
        let processes: Vec<_> = self
            .events()
            .iter()
            .map(|event| {
                let pid = event.get("pid").as_str().expect("fixture process id");
                format!("/proc/{pid}/stat")
            })
            .collect();
        assert!(!processes.is_empty());

        loop {
            let running: Vec<_> = processes.iter().filter(|stat| running(stat)).collect();
            let files = self.attempt_files();
            if running.is_empty() && files.is_empty() {
                return output;
            }

            assert!(
                Instant::now() < deadline,
                "developer wrapper left processes {running:?} and attempt files {files:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn running(stat: &str) -> bool {
    match std::fs::read_to_string(stat) {
        Ok(text) => {
            let (_, state) = text.rsplit_once(") ").expect("fixture process stat");
            !state.starts_with(['Z', 'X', 'x'])
        }
        Err(error)
            if error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(ESRCH) =>
        {
            false
        }
        Err(error) => panic!("{stat}: {error}"),
    }
}
