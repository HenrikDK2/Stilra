//! Paired memory evidence saved after each completed phase, before reports or error cleanup.

use super::profile_control;
use crate::clock::clock_ns;
use crate::common::{Result, json::Json};
use crate::proc::checkpoint::{self, Checkpoint};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct Context {
    pid: u32,
    runtime: PathBuf,
    directory: PathBuf,
    next_id: u64,
    phases: Vec<String>,
}

impl Context {
    pub(super) fn new(pid: u32, runtime: &Path, directory: &Path) -> Self {
        Self {
            pid,
            runtime: runtime.into(),
            directory: directory.into(),
            next_id: 1,
            phases: Vec::new(),
        }
    }

    pub(super) fn checkpoint(&mut self) -> Checkpoint {
        let mut sample = checkpoint::read(self.pid);
        let id = self.next_id;
        self.next_id += 1;
        let path = self.directory.join(format!("memory-stats-{id}.json"));
        let command = format!("memory-stats {id} {}", self.directory.display());
        sample.owner_request_start_ns = clock_ns().ok();
        let result = profile_control::request(&self.runtime, "wm-test", &command);
        sample.owner_request_end_ns = clock_ns().ok();
        match result {
            Ok(reply) if reply == path.to_string_lossy() && path.is_file() => {
                sample.owner_checkpoint = Some(id);
            }
            Ok(reply) => {
                sample.owner_error = Some(format!(
                    "memory checkpoint {id} did not acknowledge a completed {}: {reply}",
                    path.display()
                ));
            }
            Err(error) => sample.owner_error = Some(error),
        }
        sample
    }

    pub(super) fn record(
        &mut self,
        phase: &super::Phase,
        before: Checkpoint,
        after: Checkpoint,
    ) -> Result<()> {
        let name = Json::Str(phase.name.into()).write();
        let cpu = checkpoint::optional(phase.cpu_ns);
        let peers = phase
            .peers
            .iter()
            .map(|peer| {
                let name = Json::Str(peer.name.into()).write();
                let cpu = checkpoint::optional(peer.cpu_ns);
                let wakeups = checkpoint::optional(peer.wakeups);
                format!("{{\"name\":{name},\"cpu_ns\":{cpu},\"wakeups\":{wakeups}}}")
            })
            .collect::<Vec<_>>()
            .join(",");
        self.phases.push(format!(
            concat!(
                "{{\"name\":{},\"start_ns\":{},\"end_ns\":{},",
                "\"cpu_ns\":{},\"peers\":[{}],\"before\":{},\"after\":{}}}"
            ),
            name,
            phase.window.start,
            phase.window.end,
            cpu,
            peers,
            before.json(),
            after.json()
        ));
        self.save()
    }

    fn save(&self) -> Result<()> {
        let text = format!(
            concat!(
                "{{\"schema_version\":2,\"clock_domain\":\"linux-clock-monotonic\",",
                "\"wm_pid\":{},\"phases\":[{}]}}\n"
            ),
            self.pid,
            self.phases.join(",")
        );
        let temporary = self.directory.join(".stress.phases.json.partial");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, self.directory.join("stress.phases.json")))
            .map_err(|error| format!("stress phase evidence: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Proc;
    use crate::fixture_io::Scratch;
    use crate::stress::{Input, phase};
    use std::os::unix::net::UnixDatagram;

    fn input(root: &Path) -> Input {
        let client = || Proc {
            pid: 0,
            stdin: None,
            stdout: None,
            stderr: None,
        };
        Input {
            keys: client(),
            pointer: client(),
            size: (1, 1),
            at: (0, 0),
            lags: vec![],
            sent: vec![],
            memory: Some(Context::new(std::process::id(), root, root)),
            fixtures: None,
            peers: vec![],
        }
    }

    #[test]
    fn failed_owner_request_keeps_proc_evidence_and_an_explicit_error() {
        let root = Scratch::new("stress-memory").unwrap();
        let mut context = Context::new(std::process::id(), root.path(), root.path());
        let before = context.checkpoint();
        assert!(before.pss_kib().is_some());
        assert!(before.owner_checkpoint.is_none() && before.owner_error.is_some());
        let after = context.checkpoint();
        context
            .record(
                &phase::Phase {
                    name: "idle",
                    window: 9_007_199_254_740_993..9_007_199_254_740_995,
                    cpu_ns: Some(1_234_567),
                    peers: vec![],
                    pss_kib: None,
                    lags: vec![],
                    sent: vec![],
                },
                before,
                after,
            )
            .unwrap();
        let text = fs::read_to_string(root.path().join("stress.phases.json")).unwrap();
        assert!(text.contains("\"cpu_ns\":1234567"));
        assert!(text.contains("\"start_ns\":9007199254740993"));
        assert!(text.contains("\"end_ns\":9007199254740995"));
        assert!(text.contains("\"owner_checkpoint\":null"));
        assert_eq!(Json::parse(&text).unwrap().get("phases").items().len(), 1);
    }

    #[test]
    fn owner_checkpoint_links_only_the_acknowledged_completed_file() {
        let root = Scratch::new("mp").unwrap();
        let server = UnixDatagram::bind(root.path().join("wm-test.profile")).unwrap();
        let directory = root.path().to_owned();
        let worker = std::thread::spawn(move || {
            let mut buffer = [0; 1024];
            let (size, peer) = server.recv_from(&mut buffer).unwrap();
            let command = String::from_utf8_lossy(&buffer[..size]);
            assert_eq!(command, format!("memory-stats 1 {}", directory.display()));
            let path = directory.join("memory-stats-1.json");
            fs::write(&path, "{}").unwrap();
            server
                .send_to(
                    format!("ok {}", path.display()).as_bytes(),
                    peer.as_pathname().unwrap(),
                )
                .unwrap();
        });
        let mut context = Context::new(std::process::id(), root.path(), root.path());
        let checkpoint = context.checkpoint();
        worker.join().unwrap();
        assert_eq!(checkpoint.owner_checkpoint, Some(1));
        assert!(checkpoint.owner_error.is_none());
        assert!(checkpoint.owner_request_start_ns >= checkpoint.read_end_ns);
        assert!(checkpoint.owner_request_end_ns >= checkpoint.owner_request_start_ns);
    }

    #[test]
    fn checkpoint_reads_and_requests_stay_outside_the_timed_phase() {
        let root = Scratch::new("stress-memory-window").unwrap();
        let pid = std::process::id();
        let mut input = input(root.path());
        let (mut calls, mut body_start, mut body_end) = (0, 0, 0);
        let measured = phase::measure("test", pid, &mut input, |_| {
            calls += 1;
            body_start = clock_ns()?;
            body_end = clock_ns()?;
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert!(measured.window.start <= body_start && body_end <= measured.window.end);
        let row = &input.memory.as_ref().unwrap().phases[0];
        let (before, after) = row.split_once("\"after\":").unwrap();
        let integer = |text: &str, key: &str| {
            text.split_once(&format!("\"{key}\":"))
                .unwrap()
                .1
                .split([',', '}'])
                .next()
                .unwrap()
                .parse::<i64>()
                .unwrap()
        };
        assert!(integer(before, "read_end_ns") <= measured.window.start);
        assert!(integer(before, "owner_request_end_ns") <= measured.window.start);
        assert!(integer(after, "read_start_ns") >= measured.window.end);
        assert!(integer(after, "owner_request_start_ns") >= measured.window.end);
    }

    #[test]
    fn completed_phase_manifest_survives_a_later_workload_failure() {
        let root = Scratch::new("stress-memory-failure").unwrap();
        let pid = std::process::id();
        let mut input = input(root.path());
        phase::measure("completed", pid, &mut input, |_| Ok(())).unwrap();
        let path = root.path().join("stress.phases.json");
        let completed = fs::read_to_string(&path).unwrap();
        let manifest = Json::parse(&completed).unwrap();
        assert_eq!(manifest.get("phases").items().len(), 1);
        assert_eq!(
            manifest.get("phases").items()[0].get("name").as_str(),
            Some("completed")
        );

        let failure = phase::measure("failed", pid, &mut input, |_| Err("workload failed".into()));
        assert_eq!(failure.err().as_deref(), Some("workload failed"));
        drop(input);
        assert_eq!(fs::read_to_string(path).unwrap(), completed);
    }

    #[test]
    fn unconfirmed_scene_boundary_does_not_publish_a_completed_phase() {
        let root = Scratch::new("stress-unconfirmed").unwrap();
        let pid = std::process::id();
        let mut input = input(root.path());
        phase::measure("baseline", pid, &mut input, |_| Ok(())).unwrap();
        let path = root.path().join("stress.phases.json");
        let baseline = fs::read_to_string(&path).unwrap();
        let unconfirmed = phase::pending("unconfirmed", pid, &mut input, |_| Ok(())).unwrap();
        drop(unconfirmed);
        assert_eq!(fs::read_to_string(&path).unwrap(), baseline);
        let confirmed = phase::pending("confirmed", pid, &mut input, |_| Ok(())).unwrap();
        confirmed.finish(&mut input).unwrap();
        let saved = Json::parse(&fs::read_to_string(path).unwrap()).unwrap();
        let phases = saved.get("phases").items();
        assert_eq!(phases.len(), 2);
        assert_eq!(phases[1].get("name").as_str(), Some("confirmed"));
    }
}
